use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_binary::{Table, Value};
use acacia_node::{NodeData, NodeError, ScriptLayerNormalizer, normalize_node_script_layers};

use super::ScriptBehaviorEntry;
use super::component_tables::script_descriptor_value_to_toml;
use super::field_path::default_value_for_type;
use acacia_editor_protocol::field_path::{FieldPathSeg, format_field_path, parse_field_path};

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
        (FieldType::U64, value) if acacia_binary::value_to_u64(value).is_some() => {
            acacia_binary::u64_to_value(acacia_binary::value_to_u64(value).expect("checked above"))
        }
        (FieldType::F32, Value::Float(value)) => acacia_binary::f32_to_value(*value as f32),
        (FieldType::F32, Value::Integer(value)) => acacia_binary::f32_to_value(*value as f32),
        (FieldType::F64, Value::Integer(value)) => Value::Float(*value as f64),
        (
            FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color,
            Value::Array(values),
        ) => Value::Array(
            values
                .iter()
                .map(|value| complete_value(&FieldType::F32, value))
                .collect(),
        ),
        (FieldType::Table { fields }, Value::Table(table)) => {
            let mut complete = table.clone();
            for field in fields {
                complete.insert(field.name.clone(), script_field_value(field, table.get(&field.name)));
            }
            Value::Table(complete)
        }
        (FieldType::Array { element }, Value::Array(values)) => {
            Value::Array(values.iter().map(|value| complete_value(element, value)).collect())
        }
        _ => value.clone(),
    }
}

/// Give every field `segments` passes through in `table` a value where it
/// stores none: the default its descriptor among `fields` declares, or else the
/// zero of its type. The value the path leads to can then be edited in place.
pub(super) fn materialize_field_path(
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
        .ok_or_else(|| format!("unknown field '{root}'"))?;
    let value = table.entry(root.clone()).or_insert_with(|| script_field_default(field));
    materialize_value_path(value, &field.ty, tail)
}

fn materialize_value_path(value: &mut Value, ty: &FieldType, segments: &[FieldPathSeg]) -> Result<(), String> {
    match segments.split_first() {
        None => Ok(()),
        Some((FieldPathSeg::Key(key), tail)) => {
            let FieldType::Table { fields } = ty else {
                return Err(format!("expected a table at '{key}'"));
            };
            let field = fields
                .iter()
                .find(|field| field.name == *key)
                .ok_or_else(|| format!("unknown field '{key}'"))?;
            let table = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?;
            let value = table.entry(key.clone()).or_insert_with(|| script_field_default(field));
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

/// The descriptor field stored under `name`: the field of that name, else the field that was
/// once named `name` (`[FormerlyNamed]`).
pub(super) fn find_script_field<'a>(fields: &'a [FieldDescriptor], name: &str) -> Option<&'a FieldDescriptor> {
    fields.iter().find(|field| field.name == name).or_else(|| {
        fields
            .iter()
            .find(|field| field.former_names.iter().any(|former| former == name))
    })
}

/// The value `table` stores for `field`: under its current name, else under the first of its
/// former names that is stored.
pub(super) fn stored_script_field<'a>(table: &'a Table, field: &FieldDescriptor) -> Option<&'a Value> {
    table
        .get(&field.name)
        .or_else(|| field.former_names.iter().find_map(|name| table.get(name)))
}

/// Move values stored under a former field name to the field's current name, at every table
/// level. When both are stored the current one wins; former keys are always dropped.
pub(super) fn rename_former_script_keys(table: &mut Table, fields: &[FieldDescriptor]) {
    for field in fields {
        for former in &field.former_names {
            if let Some(value) = table.remove(former) {
                table.entry(field.name.clone()).or_insert(value);
            }
        }
        if let (FieldType::Table { fields }, Some(Value::Table(nested))) = (&field.ty, table.get_mut(&field.name)) {
            rename_former_script_keys(nested, fields);
        }
    }
}

/// Rewrite every field name along a field path that names a former field to the field's
/// current name, as far as the path follows the descriptor's shape.
pub(super) fn canonicalize_script_segments(fields: &[FieldDescriptor], segments: &mut [FieldPathSeg]) {
    let mut fields = Some(fields);
    let mut ty: Option<&FieldType> = None;
    for segment in segments {
        match segment {
            FieldPathSeg::Key(key) => {
                let Some(field) = fields.and_then(|fields| find_script_field(fields, key)) else {
                    return;
                };
                key.clone_from(&field.name);
                ty = Some(&field.ty);
            }
            FieldPathSeg::Index(_) => match ty {
                Some(FieldType::Array { element }) => ty = Some(element),
                _ => return,
            },
        }
        fields = match ty {
            Some(FieldType::Table { fields }) => Some(fields),
            _ => None,
        };
    }
}

/// `path` with every field it names by a former name written under the field's current name.
pub(super) fn canonical_script_field_path(fields: &[FieldDescriptor], path: &str) -> String {
    let Some(mut segments) = parse_field_path(path) else {
        return path.to_string();
    };
    canonicalize_script_segments(fields, &mut segments);
    format_field_path(&segments)
}

/// Move every script the layers `node` authors (its own scripts, each instance override and
/// each structurally added node) store under a former script name to the script's current
/// name, and every former field key to the field's current name.
pub(super) fn rename_former_script_layer_keys(
    node: &mut NodeData,
    behaviors: &[ScriptBehaviorEntry],
) -> Result<(), NodeError> {
    normalize_node_script_layers(node, &ScriptBehaviors(behaviors))
}

/// The scripts the editor's behaviour manifests describe.
struct ScriptBehaviors<'a>(&'a [ScriptBehaviorEntry]);

impl ScriptLayerNormalizer for ScriptBehaviors<'_> {
    fn current_script_name(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|behavior| behavior.former_names.iter().any(|former| former == name))
            .map(|behavior| behavior.full_name.as_str())
    }

    fn normalize_table(&self, script: &str, table: &mut Table) -> Result<(), NodeError> {
        if let Some(behavior) = self.0.iter().find(|behavior| behavior.full_name == script) {
            rename_former_script_keys(table, &behavior.descriptor.fields);
        }
        Ok(())
    }
}

/// Address a script field path at the field's current name in `table`: former keys move to
/// their current names and the path's root is rewritten the same way.
pub(super) fn canonicalize_script_path(table: &mut Table, fields: &[FieldDescriptor], segments: &mut [FieldPathSeg]) {
    rename_former_script_keys(table, fields);
    canonicalize_script_segments(fields, segments);
}

pub(super) fn normalize_script_table(table: &mut Table, baseline: &Table, fields: &[FieldDescriptor]) {
    rename_former_script_keys(table, fields);
    for field in fields {
        let source = stored_script_field(baseline, field);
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
