use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_binary::{Table, Value};

use super::component_tables::script_descriptor_value_to_toml;
use super::field_path::{default_value_for_type, FieldPathSeg};

pub(super) fn script_field_default(field: &FieldDescriptor) -> Value {
    field
        .default_value
        .as_ref()
        .and_then(|value| script_descriptor_value_to_toml(&value.0, &field.ty))
        .unwrap_or_else(|| match &field.ty {
            FieldType::Table { fields } => Value::Table(
                fields
                    .iter()
                    .map(|field| (field.name.clone(), script_field_default(field)))
                    .collect(),
            ),
            ty => default_value_for_type(ty),
        })
}

pub(super) fn script_field_value(field: &FieldDescriptor, stored: Option<&Value>) -> Value {
    let default = script_field_default(field);
    complete_value(&field.ty, stored.unwrap_or(&default))
}

fn complete_value(ty: &FieldType, value: &Value) -> Value {
    match (ty, value) {
        (FieldType::F32 | FieldType::F64, Value::Integer(value)) => Value::Float(*value as f64),
        (
            FieldType::Vec2
            | FieldType::Vec3
            | FieldType::Vec4
            | FieldType::Quat
            | FieldType::Color,
            Value::Array(values),
        ) => Value::Array(
            values
                .iter()
                .map(|value| complete_value(&FieldType::F64, value))
                .collect(),
        ),
        (FieldType::Table { fields }, Value::Table(table)) => {
            let mut complete = table.clone();
            for field in fields {
                complete.insert(
                    field.name.clone(),
                    script_field_value(field, table.get(&field.name)),
                );
            }
            Value::Table(complete)
        }
        (FieldType::Array { element }, Value::Array(values)) => Value::Array(
            values
                .iter()
                .map(|value| complete_value(element, value))
                .collect(),
        ),
        _ => value.clone(),
    }
}

pub(super) fn materialize_script_path(
    table: &mut Table,
    fields: &[FieldDescriptor],
    segments: &[FieldPathSeg],
) -> Result<(), String> {
    let Some((FieldPathSeg::Key(root), tail)) = segments.split_first() else {
        return Err("field path must start with a field name".to_string());
    };
    let field = fields
        .iter()
        .find(|field| field.name == *root)
        .ok_or_else(|| format!("unknown script field '{root}'"))?;
    let value = table
        .entry(root.clone())
        .or_insert_with(|| script_field_default(field));
    materialize_value_path(value, &field.ty, tail)
}

fn materialize_value_path(
    value: &mut Value,
    ty: &FieldType,
    segments: &[FieldPathSeg],
) -> Result<(), String> {
    match segments.split_first() {
        None => Ok(()),
        Some((FieldPathSeg::Key(key), tail)) => {
            let FieldType::Table { fields } = ty else {
                return Err(format!("expected a table at '{key}'"));
            };
            let field = fields
                .iter()
                .find(|field| field.name == *key)
                .ok_or_else(|| format!("unknown script field '{key}'"))?;
            let table = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?;
            let value = table
                .entry(key.clone())
                .or_insert_with(|| script_field_default(field));
            materialize_value_path(value, &field.ty, tail)
        }
        Some((FieldPathSeg::Index(index), tail)) => {
            let FieldType::Array { element } = ty else {
                return Err(format!("expected an array at index {index}"));
            };
            let value = value
                .as_array_mut()
                .and_then(|values| values.get_mut(*index))
                .ok_or_else(|| format!("array index {index} is out of bounds"))?;
            materialize_value_path(value, element, tail)
        }
    }
}

pub(super) fn normalize_script_table(
    table: &mut Table,
    baseline: &Table,
    fields: &[FieldDescriptor],
) {
    for field in fields {
        let source = baseline.get(&field.name);
        if script_field_value(field, table.get(&field.name)) == script_field_value(field, source) {
            match source {
                Some(source) => {
                    table.insert(field.name.clone(), source.clone());
                }
                None => {
                    table.remove(&field.name);
                }
            }
        }
    }
}
