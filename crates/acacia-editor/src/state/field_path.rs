use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_editor_protocol::field_path::FieldPathSeg;

use super::component_tables::{enum_member_value, script_descriptor_value_to_toml};
use super::field_hints::{FieldRange, field_at};

/// Walk a component's declared [`FieldDescriptor`] list alongside `segs` to
/// find the leaf field descriptor. Returns `None` for array-element paths or
/// paths that do not match the component's shape.
pub(super) fn resolve_leaf_descriptor<'a>(
    fields: &'a [FieldDescriptor],
    segs: &[FieldPathSeg],
) -> Option<&'a FieldDescriptor> {
    let (FieldPathSeg::Key(root), rest) = segs.split_first()? else {
        return None;
    };
    let mut current = fields.iter().find(|field| &field.name == root)?;
    for seg in rest {
        let FieldPathSeg::Key(key) = seg else {
            return None;
        };
        let FieldType::Table { fields } = &current.ty else {
            return None;
        };
        current = fields.iter().find(|field| &field.name == key)?;
    }
    Some(current)
}

/// Remove the leaf key at `segs` from a component table. Returns `true` when
/// the key existed and was removed, or `false` when it was already absent.
pub(super) fn remove_field_path_value(table: &mut acacia_binary::Table, segs: &[FieldPathSeg]) -> bool {
    let Some((FieldPathSeg::Key(top), rest)) = segs.split_first() else {
        return false;
    };
    if rest.is_empty() {
        return table.remove(top).is_some();
    }
    let Some(mut current) = table.get_mut(top) else {
        return false;
    };
    let Some((FieldPathSeg::Key(leaf), parents)) = rest.split_last() else {
        return false;
    };
    for seg in parents {
        let FieldPathSeg::Key(key) = seg else {
            return false;
        };
        let Some(next) = current.as_table_mut().and_then(|map| map.get_mut(key)) else {
            return false;
        };
        current = next;
    }
    current.as_table_mut().is_some_and(|map| map.remove(leaf).is_some())
}

/// Walk a field's declared [`FieldType`] alongside the trailing path segments to
/// find the leaf value's type, so nested edits parse against the right type.
/// `None` if the path does not match the type's shape.
pub(crate) fn resolve_leaf_type<'a>(mut ty: &'a FieldType, segs: &[FieldPathSeg]) -> Option<&'a FieldType> {
    for seg in segs {
        match (seg, ty) {
            (FieldPathSeg::Key(key), FieldType::Table { fields }) => {
                ty = &fields.iter().find(|field| &field.name == key)?.ty;
            }
            (FieldPathSeg::Index(_), FieldType::Array { element }) => {
                ty = element;
            }
            _ => return None,
        }
    }
    Some(ty)
}

pub(super) fn field_path_value<'a>(
    table: &'a acacia_binary::Table,
    segments: &[FieldPathSeg],
) -> Option<&'a acacia_binary::Value> {
    let FieldPathSeg::Key(root) = segments.first()? else {
        return None;
    };
    let mut value = table.get(root)?;
    for segment in &segments[1..] {
        value = match segment {
            FieldPathSeg::Key(key) => value.as_table()?.get(key)?,
            FieldPathSeg::Index(index) => value.as_array()?.get(*index)?,
        };
    }
    Some(value)
}

/// Set the leaf at `segs` within a component's TOML table to `leaf`. `segs[0]`
/// keys into `table`; deeper segments traverse existing nested tables/arrays
/// (intermediate containers must already exist). Returns a human-readable error
/// on a type/shape mismatch.
pub(super) fn set_field_path_value(
    table: &mut acacia_binary::Table,
    segs: &[FieldPathSeg],
    leaf: acacia_binary::Value,
) -> Result<(), String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    if segs.len() == 1 {
        table.insert(top.clone(), leaf);
        return Ok(());
    }
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    set_value_path(entry, &segs[1..], leaf)
}

fn set_value_path(
    value: &mut acacia_binary::Value,
    segs: &[FieldPathSeg],
    leaf: acacia_binary::Value,
) -> Result<(), String> {
    match segs.split_first() {
        None => {
            *value = leaf;
            Ok(())
        }
        Some((FieldPathSeg::Key(key), rest)) => {
            let table = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?;
            let entry = table
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            set_value_path(entry, rest, leaf)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let array = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?;
            let entry = array
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            set_value_path(entry, rest, leaf)
        }
    }
}

/// An in-place edit to an array field inside a component (inspector array UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentArrayOp {
    /// Append a default-valued element.
    Insert,
    /// Remove the element at this index.
    Remove(usize),
    /// Move the element from one index to another.
    Move { from: usize, to: usize },
}

/// Build the default TOML value for a single field descriptor: its declared
/// default when present, else the default of its type (clamped to any scalar
/// `Range` attribute on the field).
pub(crate) fn default_value_for_field(field: &FieldDescriptor) -> acacia_binary::Value {
    if let Some(value) = field
        .default_value
        .as_ref()
        .and_then(|value| script_descriptor_value_to_toml(&value.0, &field.ty))
    {
        return value;
    }
    let value = default_value_for_type(&field.ty);
    match FieldRange::of(field) {
        Some(range) if !matches!(field.ty, FieldType::Array { .. }) => {
            acacia_node::normalize_component_field_value(&field.ty, &range.clamp(value))
        }
        _ => value,
    }
}

/// Build the default TOML value for a newly appended element of the array at
/// `path` among `fields`, clamping numeric elements to any `Range` on the
/// array field.
pub(super) fn default_array_element(
    fields: &[FieldDescriptor],
    path: &[FieldPathSeg],
    element_ty: &FieldType,
) -> acacia_binary::Value {
    let value = default_value_for_type(element_ty);
    match field_at(fields, path).and_then(FieldRange::of) {
        Some(range) => acacia_node::normalize_component_field_value(element_ty, &range.clamp(value)),
        None => value,
    }
}

/// Build a default TOML value for a field type, used when appending a new array
/// element in the inspector.
pub(crate) fn default_value_for_type(ty: &FieldType) -> acacia_binary::Value {
    match ty {
        FieldType::Bool => acacia_binary::Value::Boolean(false),
        FieldType::I8
        | FieldType::I16
        | FieldType::I32
        | FieldType::I64
        | FieldType::U8
        | FieldType::U16
        | FieldType::U32
        | FieldType::U64 => acacia_binary::Value::Integer(0),
        FieldType::F32 | FieldType::F64 => acacia_binary::Value::Float(0.0),
        FieldType::String | FieldType::AssetRef { .. } | FieldType::EntityRef | FieldType::ComponentRef { .. } => {
            acacia_binary::Value::String(String::new())
        }
        FieldType::Reference { .. } => acacia_binary::Value::Integer(0),
        FieldType::Enum { variants, values } => enum_member_value(variants, values, 0),
        FieldType::Vec2 => acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 2]),
        FieldType::Vec3 => acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 3]),
        FieldType::Vec4 => acacia_binary::Value::Array(vec![acacia_binary::Value::Float(0.0); 4]),
        FieldType::Quat | FieldType::Color => acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(1.0),
        ]),
        FieldType::Table { fields } => {
            let mut table = acacia_binary::Table::new();
            for field in fields.iter().filter(|field| field.visibility.serializable) {
                table.insert(field.name.clone(), default_value_for_field(field));
            }
            acacia_binary::Value::Table(table)
        }
        FieldType::Array { .. } => acacia_binary::Value::Array(Vec::new()),
        FieldType::Bytes | FieldType::Custom { .. } => acacia_binary::Value::String(String::new()),
    }
}

/// Resolve a mutable reference to the TOML value at `segs` (relative to a value).
fn value_at_path_mut<'a>(
    value: &'a mut acacia_binary::Value,
    segs: &[FieldPathSeg],
) -> Result<&'a mut acacia_binary::Value, String> {
    match segs.split_first() {
        None => Ok(value),
        Some((FieldPathSeg::Key(key), rest)) => {
            let entry = value
                .as_table_mut()
                .ok_or_else(|| format!("expected a table at '{key}'"))?
                .get_mut(key)
                .ok_or_else(|| format!("missing key '{key}' in path"))?;
            value_at_path_mut(entry, rest)
        }
        Some((FieldPathSeg::Index(idx), rest)) => {
            let entry = value
                .as_array_mut()
                .ok_or_else(|| format!("expected an array at index {idx}"))?
                .get_mut(*idx)
                .ok_or_else(|| format!("array index {idx} is out of bounds"))?;
            value_at_path_mut(entry, rest)
        }
    }
}

/// Resolve a mutable reference to the TOML array a component field path points
/// to (`segs[0]` keys into the component table).
pub(super) fn array_at_path<'a>(
    table: &'a mut acacia_binary::Table,
    segs: &[FieldPathSeg],
) -> Result<&'a mut Vec<acacia_binary::Value>, String> {
    let FieldPathSeg::Key(top) = &segs[0] else {
        return Err("path must start with a field name".to_string());
    };
    let entry = table
        .get_mut(top)
        .ok_or_else(|| format!("field '{top}' is not set on this node yet"))?;
    let value = value_at_path_mut(entry, &segs[1..])?;
    value
        .as_array_mut()
        .ok_or_else(|| "field path does not point to an array".to_string())
}
