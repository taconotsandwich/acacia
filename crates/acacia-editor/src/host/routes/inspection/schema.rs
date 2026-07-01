use std::collections::BTreeMap;

use acacia_api_desc::{
    ComponentDescriptor, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
};

use crate::{
    host::{
        object, object_bool_field, object_f64_field, object_i64_field, object_string_field,
        EditorHostErrorKind, EditorHostResponse, EditorHostValue,
    },
    state::{EditorPanelSnapshot, Node},
};

pub(super) fn component_descriptor<'a>(
    manifest: &'a DescriptorManifest,
    component: &str,
) -> Option<&'a ComponentDescriptor> {
    manifest.components.iter().find(|descriptor| {
        descriptor.name == component
            || descriptor.key.as_str() == component
            || descriptor.id.to_string() == component
            || (!descriptor.display_name.is_empty() && descriptor.display_name == component)
    })
}

pub(super) fn missing_component_manifest_response() -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "No component descriptor manifest is loaded.",
    )
}

pub(super) fn attached_component_descriptors<'a>(
    node: &Node,
    manifest: &'a DescriptorManifest,
) -> Vec<&'a ComponentDescriptor> {
    node.components
        .keys()
        .filter_map(|component| component_descriptor(manifest, component))
        .collect()
}

pub(super) fn inspector_context_value(
    snapshot: &EditorPanelSnapshot,
    manifest: &DescriptorManifest,
    targets: &[String],
) -> EditorHostValue {
    let target_values = EditorHostValue::List(
        targets
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect(),
    );
    let Some(first_target) = targets.first() else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };
    let Some(first_node) = snapshot.nodes.iter().find(|node| node.id == *first_target) else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };

    let component_states = attached_component_descriptors(first_node, manifest)
        .into_iter()
        .map(|descriptor| inspector_component_state_value(snapshot, manifest, targets, descriptor))
        .collect();
    object([
        ("nodes", target_values),
        ("components", EditorHostValue::List(component_states)),
    ])
}

fn inspector_component_state_value(
    snapshot: &EditorPanelSnapshot,
    _manifest: &DescriptorManifest,
    targets: &[String],
    descriptor: &ComponentDescriptor,
) -> EditorHostValue {
    let properties = descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.editor_visible)
        .map(|field| {
            let values = targets
                .iter()
                .filter_map(|target| {
                    snapshot
                        .nodes
                        .iter()
                        .find(|node| node.id == *target)
                        .and_then(|node| node.components.get(&descriptor.name))
                        .and_then(toml::Value::as_table)
                        .map(|table| {
                            property_value_for_field(
                                &field.ty,
                                table.get(&field.name),
                                field.default_value.as_ref(),
                            )
                        })
                })
                .collect::<Vec<_>>();
            let first = values.first().cloned().unwrap_or_else(|| {
                property_value_for_field(&field.ty, None, field.default_value.as_ref())
            });
            let has_multiple_values = values.iter().any(|value| value != &first);
            // A property is overridden if any target's effective value differs
            // from its node_asset baseline (only set for node_asset-instance members).
            let is_overridden = targets.iter().any(|target| {
                let Some(baseline_components) = snapshot.instance_baselines.get(target) else {
                    return false;
                };
                let Some(node) = snapshot.nodes.iter().find(|node| node.id == *target) else {
                    return false;
                };
                let Some(table) = node
                    .components
                    .get(&descriptor.name)
                    .and_then(toml::Value::as_table)
                else {
                    return false;
                };
                let value = property_value_for_field(
                    &field.ty,
                    table.get(&field.name),
                    field.default_value.as_ref(),
                );
                let baseline = property_value_for_field(
                    &field.ty,
                    baseline_components
                        .get(&descriptor.name)
                        .and_then(toml::Value::as_table)
                        .and_then(|baseline| baseline.get(&field.name)),
                    field.default_value.as_ref(),
                );
                value != baseline
            });
            object([
                ("schema", property_schema_value(field)),
                ("value", first),
                ("hasMultipleValues", has_multiple_values.into()),
                ("isOverridden", is_overridden.into()),
            ])
        })
        .collect();
    object([
        ("schema", component_schema_value(descriptor)),
        ("properties", EditorHostValue::List(properties)),
    ])
}

pub(super) fn component_schema_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("componentType", component_type_ref_value(descriptor)),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
        ("source", "Generated".into()),
        ("allowMultiple", false.into()),
        (
            "properties",
            EditorHostValue::List(
                descriptor
                    .fields
                    .iter()
                    .filter(|field| field.visibility.editor_visible)
                    .map(property_schema_value)
                    .collect(),
            ),
        ),
    ])
}

fn component_type_ref_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("stableId", descriptor.key.as_str().to_string().into()),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
    ])
}

fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
    }
}

pub(super) fn property_schema_value(field: &FieldDescriptor) -> EditorHostValue {
    object([
        ("path", field.name.clone().into()),
        ("displayName", field_display_name(field).to_string().into()),
        ("kind", inspector_field_kind(&field.ty).into()),
        ("typeName", inspector_type_name(&field.ty).into()),
        ("source", "Generated".into()),
        ("isReadOnly", (!field_is_inline_editable(&field.ty)).into()),
        ("isNullable", false.into()),
        ("group", EditorHostValue::Null),
        ("tooltip", EditorHostValue::Null),
        ("min", EditorHostValue::Null),
        ("max", EditorHostValue::Null),
        ("options", property_options_value(&field.ty)),
    ])
}

fn field_display_name(field: &FieldDescriptor) -> &str {
    if field.display_name.is_empty() {
        field.name.as_str()
    } else {
        field.display_name.as_str()
    }
}

fn inspector_field_kind(ty: &FieldType) -> &'static str {
    match ty {
        FieldType::Bool => "Bool",
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => "Int",
        FieldType::F32 | FieldType::F64 => "Float",
        FieldType::String => "String",
        FieldType::Vec2 => "Vector2",
        FieldType::Vec3 => "Vector3",
        FieldType::Vec4 => "Vector4",
        FieldType::Quat => "Quaternion",
        FieldType::Color => "Color",
        FieldType::Enum { .. } => "Enum",
        FieldType::AssetRef { .. } => "Asset",
        FieldType::EntityRef => "Node",
        FieldType::Table { .. } => "Object",
        FieldType::Array { .. } => "Array",
        FieldType::Bytes | FieldType::Custom { .. } => "Object",
    }
}

fn inspector_type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::Bool => "bool".to_string(),
        FieldType::I32 => "i32".to_string(),
        FieldType::I64 => "i64".to_string(),
        FieldType::U32 => "u32".to_string(),
        FieldType::U64 => "u64".to_string(),
        FieldType::F32 => "f32".to_string(),
        FieldType::F64 => "f64".to_string(),
        FieldType::String => "string".to_string(),
        FieldType::Vec2 => "Vector2".to_string(),
        FieldType::Vec3 => "Vector3".to_string(),
        FieldType::Vec4 => "Vector4".to_string(),
        FieldType::Quat => "Quaternion".to_string(),
        FieldType::Color => "Color".to_string(),
        FieldType::Enum { .. } => "enum".to_string(),
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string())
            .unwrap_or_else(|| "Asset".to_string()),
        FieldType::EntityRef => "NodeRef".to_string(),
        FieldType::Table { .. } => "Table".to_string(),
        FieldType::Array { element } => format!("Array<{}>", inspector_type_name(element)),
        FieldType::Bytes => "bytes".to_string(),
        FieldType::Custom { descriptor } => descriptor.key.as_str().to_string(),
    }
}

fn property_options_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Enum { variants } => EditorHostValue::List(
            variants
                .iter()
                .map(|variant| {
                    object([
                        ("value", variant.clone().into()),
                        ("displayName", variant.clone().into()),
                    ])
                })
                .collect(),
        ),
        _ => EditorHostValue::List(Vec::new()),
    }
}

fn field_is_inline_editable(ty: &FieldType) -> bool {
    matches!(
        ty,
        FieldType::Bool
            | FieldType::I32
            | FieldType::I64
            | FieldType::U32
            | FieldType::U64
            | FieldType::F32
            | FieldType::F64
            | FieldType::String
            | FieldType::Vec2
            | FieldType::Vec3
            | FieldType::Vec4
            | FieldType::Quat
            | FieldType::Color
            | FieldType::Enum { .. }
            | FieldType::AssetRef { .. }
            | FieldType::EntityRef
    )
}

pub(super) fn property_value_for_field(
    ty: &FieldType,
    stored: Option<&toml::Value>,
    default: Option<&DescriptorValue>,
) -> EditorHostValue {
    stored
        .map(|value| property_value_from_toml(ty, value))
        .or_else(|| default.map(|value| property_value_from_json(ty, &value.0)))
        .unwrap_or_else(|| property_default_value(ty))
}

fn property_value_from_toml(ty: &FieldType, value: &toml::Value) -> EditorHostValue {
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
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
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
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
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
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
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
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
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
        FieldType::Enum { variants } => property_text_value(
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
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_fields(kind: &'static str) -> BTreeMap<String, EditorHostValue> {
    BTreeMap::from([("kind".to_string(), kind.into())])
}

fn property_null_value() -> EditorHostValue {
    EditorHostValue::Object(property_value_fields("Null"))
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

fn property_vector_value(
    kind: &'static str,
    field: &'static str,
    values: Option<Vec<f64>>,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), f64_values(values.unwrap_or_default()));
    EditorHostValue::Object(fields)
}

fn toml_number(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Integer(value) => Some(*value as f64),
        toml::Value::Float(value) => Some(*value),
        _ => None,
    }
}

fn toml_number_list(value: &toml::Value, expected_len: usize) -> Option<Vec<f64>> {
    let toml::Value::Array(values) = value else {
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

pub(super) fn property_value_to_edit_string(value: &EditorHostValue) -> Result<String, String> {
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
