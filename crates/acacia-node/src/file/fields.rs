use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_api_desc::{ComponentDescriptor, FieldDescriptor, FieldId, FieldType};
use acacia_core::__private::collections::{HashMap, HashSet};

use super::ComponentPayloadError;

pub(super) fn encode_component_fields(
    descriptor: &ComponentDescriptor,
    fields: &acacia_binary::Value,
) -> Result<acacia_binary::Table, ComponentPayloadError> {
    let Some(table) = fields.as_table() else {
        return Err(ComponentPayloadError::ComponentValueMustBeTable {
            component: descriptor.name.clone(),
        });
    };

    let mut encoded = acacia_binary::Table::new();
    encode_field_table(descriptor, &descriptor.fields, Vec::new(), table, &mut encoded)?;
    Ok(encoded)
}

fn encode_field_table(
    descriptor: &ComponentDescriptor,
    field_descriptors: &[FieldDescriptor],
    prefix: Vec<String>,
    table: &acacia_binary::Table,
    encoded: &mut acacia_binary::Table,
) -> Result<(), ComponentPayloadError> {
    let mut declared = HashSet::new();
    for field in field_descriptors {
        declared.insert(field.name.as_str());
        if !field.visibility.serializable {
            continue;
        }

        let Some(value) = table.get(&field.name) else {
            continue;
        };
        let mut path = prefix.clone();
        path.push(field.name.clone());

        match &field.ty {
            FieldType::Table { fields } => {
                let Some(child_table) = value.as_table() else {
                    return Err(ComponentPayloadError::FieldMustBeTable {
                        component: descriptor.name.clone(),
                        field: path.join("."),
                    });
                };
                encode_field_table(descriptor, fields, path, child_table, encoded)?;
            }
            _ => {
                let field_id = FieldId::from_component_field(&descriptor.key, &path.join("."));
                encoded.insert(field_id.to_string(), normalize_component_field_value(&field.ty, value));
            }
        }
    }

    for key in table.keys() {
        if !declared.contains(key.as_str()) {
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{}.{}", prefix.join("."), key)
            };
            return Err(ComponentPayloadError::UndeclaredField {
                component: descriptor.name.clone(),
                field: path,
            });
        }
    }

    Ok(())
}

/// Normalize `f32`-backed scalars and vector/color components in `value` for
/// `ty` to their shortest round-trip decimal `f64` without materializing
/// omitted table keys, leaving `FieldType::F64` values exact.
pub fn normalize_component_field_value(ty: &FieldType, value: &acacia_binary::Value) -> acacia_binary::Value {
    match (ty, value) {
        (FieldType::F32, acacia_binary::Value::Float(number)) => acacia_binary::f32_to_value(*number as f32),
        (FieldType::F32, acacia_binary::Value::Integer(number)) => acacia_binary::f32_to_value(*number as f32),
        (
            FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color,
            acacia_binary::Value::Array(items),
        ) => acacia_binary::Value::Array(
            items
                .iter()
                .map(|item| normalize_component_field_value(&FieldType::F32, item))
                .collect(),
        ),
        (FieldType::Array { element }, acacia_binary::Value::Array(items)) => acacia_binary::Value::Array(
            items
                .iter()
                .map(|item| normalize_component_field_value(element, item))
                .collect(),
        ),
        (FieldType::Table { fields }, acacia_binary::Value::Table(table)) => {
            let mut normalized = table.clone();
            for field in fields {
                if let Some(entry) = normalized.get(&field.name).cloned() {
                    normalized.insert(field.name.clone(), normalize_component_field_value(&field.ty, &entry));
                }
            }
            acacia_binary::Value::Table(normalized)
        }
        _ => value.clone(),
    }
}

/// The keys a stored component holds its fields under: what the field ids of
/// one component descriptor name.
pub(crate) struct StoredFields {
    /// The path of each serializable field. The first field declared under an
    /// id has it.
    paths: HashMap<FieldId, Vec<String>>,
    /// The fields that may hold asset references, in declaration order.
    pub(crate) references: Vec<StoredReferenceField>,
}

/// A field that holds an asset reference, or a list whose elements may.
pub(crate) struct StoredReferenceField {
    /// The field id as the stored table spells it.
    pub(crate) key: String,
    /// The dotted field path.
    pub(crate) path: String,
    pub(crate) ty: FieldType,
}

impl StoredFields {
    pub(crate) fn new(descriptor: &ComponentDescriptor) -> Self {
        let mut stored = Self {
            paths: HashMap::new(),
            references: Vec::new(),
        };
        stored.add(descriptor, &descriptor.fields, &[]);
        stored
    }

    fn add(&mut self, descriptor: &ComponentDescriptor, fields: &[FieldDescriptor], prefix: &[String]) {
        for field in fields.iter().filter(|field| field.visibility.serializable) {
            let mut segments = prefix.to_vec();
            segments.push(field.name.clone());
            let path = segments.join(".");
            let id = FieldId::from_component_field(&descriptor.key, &path);
            self.paths.entry(id).or_insert_with(|| segments.clone());
            match &field.ty {
                FieldType::Table { fields } => self.add(descriptor, fields, &segments),
                FieldType::AssetRef { .. } | FieldType::Array { .. } => self.references.push(StoredReferenceField {
                    key: id.to_string(),
                    path,
                    ty: field.ty.clone(),
                }),
                _ => {}
            }
        }
    }

    pub(super) fn path(&self, id: FieldId) -> Option<&[String]> {
        self.paths.get(&id).map(Vec::as_slice)
    }
}

pub(super) fn set_nested_value(
    table: &mut acacia_binary::Table,
    path: &[String],
    value: acacia_binary::Value,
) -> Result<(), ComponentPayloadError> {
    let (last, parents) = path.split_last().ok_or(ComponentPayloadError::EmptyFieldPath)?;
    let mut current = table;
    for segment in parents {
        let entry = current
            .entry(segment.clone())
            .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
        current = entry
            .as_table_mut()
            .ok_or_else(|| ComponentPayloadError::FieldPathSegmentNotTable {
                segment: segment.clone(),
            })?;
    }
    current.insert(last.clone(), value);
    Ok(())
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/file/stored_fields.rs"]
mod tests;
