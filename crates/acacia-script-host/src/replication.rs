use alloc::{format, string::String, vec, vec::Vec};

use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_ecs::{Entity, World};
use acacia_script_fields::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
    FieldBlobEntry, FieldEntry, FieldMapLayoutError, FixedBlobApplyError, blob_to_value_table, dynamic_binary_to_value,
    dynamic_value_to_binary, element_fixed_size, reflection::seal_script_layout_fingerprint,
    try_apply_value_table_to_blob,
};
use acacia_script_fields::{DynamicFieldValue, DynamicScriptFields, ReplicationPolicy, ScriptFieldAccessError};
use acacia_script_manifest::{FieldContainer, FieldKind};

use crate::field_access::PreparedScriptFields;
use crate::registry::ScriptFieldInfo;
use crate::{field_access::ScriptFieldValues, registry::ScriptTypeEntry};

use acacia_script_fields::ScriptFieldSnapshot;

/// Error returned when compiling, capturing, or preparing replicated native script fields.
#[derive(Debug)]
pub enum ScriptFieldReplicationError {
    DictionaryMissingChildren { field: String },
    UnsupportedFieldTag { tag: u8 },
    LayoutOffsetOverflow,
    LayoutSizeOverflow,
    SealFingerprint(FieldMapLayoutError),
    NoFieldAccess,
    ColumnNotRegistered,
    CaptureFailed(ScriptFieldAccessError),
    PrepareFailed(ScriptFieldAccessError),
    FixedLengthMismatch { expected: usize, actual: usize },
    MissingDynamicField { field: String },
    InvalidDynamicField { field: String },
    EncodeDynamicField { field: String },
    ApplyFixedFields(FixedBlobApplyError),
    EncodeTable(acacia_binary::BinaryError),
}

impl core::fmt::Display for ScriptFieldReplicationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::DictionaryMissingChildren { field } => {
                write!(f, "dictionary field {field} has no Key and Value")
            }
            Self::UnsupportedFieldTag { tag } => write!(f, "unsupported field tag {tag}"),
            Self::LayoutOffsetOverflow => f.write_str("native script field layout exceeds u16 offsets"),
            Self::LayoutSizeOverflow => f.write_str("native script field layout overflows u32"),
            Self::SealFingerprint(source) => write!(f, "{source}"),
            Self::NoFieldAccess => f.write_str("native script has no field access bindings"),
            Self::ColumnNotRegistered => f.write_str("native script column is not registered"),
            Self::CaptureFailed(source) => write!(f, "native field capture failed: {source}"),
            Self::PrepareFailed(source) => write!(f, "native field preparation failed: {source}"),
            Self::FixedLengthMismatch { expected, actual } => {
                write!(
                    f,
                    "native script fixed fields have the wrong length: expected {expected}, got {actual}"
                )
            }
            Self::MissingDynamicField { field } => write!(f, "missing dynamic field {field}"),
            Self::InvalidDynamicField { field } => write!(f, "invalid dynamic field {field}"),
            Self::EncodeDynamicField { field } => write!(f, "cannot encode native field {field}"),
            Self::ApplyFixedFields(source) => write!(f, "{source}"),
            Self::EncodeTable(source) => write!(f, "native fields cannot be encoded: {source}"),
        }
    }
}

impl core::error::Error for ScriptFieldReplicationError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::SealFingerprint(source) => Some(source),
            Self::CaptureFailed(source) | Self::PrepareFailed(source) => Some(source),
            Self::ApplyFixedFields(source) => Some(source),
            Self::EncodeTable(source) => Some(source),
            _ => None,
        }
    }
}

/// Compile native declarations into the same canonical field metadata used by C#.
pub fn script_field_metadata(entry: &ScriptTypeEntry) -> Result<FieldBlobEntry, ScriptFieldReplicationError> {
    let mut metadata = FieldBlobEntry {
        type_id: entry.type_id().value(),
        layout_fingerprint: 0,
        network_schema_id: 0,
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    };
    for field in entry.fields() {
        push_field(&mut metadata, field.name.clone(), field, field.replication)?;
    }
    let defaults = entry
        .fields()
        .iter()
        .filter_map(|field| field.default.clone().map(|value| (field.name.clone(), value)))
        .collect();
    let snapshot = encode_field_values(&metadata, defaults)?;
    metadata.default_blob = snapshot.fixed;
    metadata.dynamic_defaults = metadata
        .dynamic_fields
        .iter()
        .filter_map(|field| {
            snapshot
                .dynamic
                .get(metadata.type_id, &field.name)
                .map(|value| DynamicFieldDefault {
                    name: field.name.clone(),
                    bytes: value.bytes.clone(),
                })
        })
        .collect();
    seal_script_layout_fingerprint(metadata).map_err(ScriptFieldReplicationError::SealFingerprint)
}

/// Add one authored field to the canonical metadata. A struct field adds each
/// of its members under its dotted path, as its own fixed or dynamic leaf with
/// the root's replication policy, the way C# stages an aggregate root's leaves
/// one by one. A collection is one dynamic field: a list or set of its
/// elements, a dictionary of its `Key` and `Value`, each struct among them a
/// flat row of the struct's leaves.
fn push_field(
    metadata: &mut FieldBlobEntry,
    name: String,
    field: &ScriptFieldInfo,
    replication: ReplicationPolicy,
) -> Result<(), ScriptFieldReplicationError> {
    if field.kind == FieldKind::Table && field.container == FieldContainer::Single {
        for member in &field.children {
            push_field(metadata, format!("{name}.{}", member.name), member, replication)?;
        }
        return Ok(());
    }
    let mut dynamic = DynamicFieldEntry {
        former_names: Vec::new(),
        kind: DynamicFieldKind::Scalar,
        replication,
        element_tag: 0,
        key_tag: 0,
        value_tag: 0,
        name,
        element_layout: Vec::new(),
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    };
    match field.container {
        FieldContainer::Single => {
            let tag = field_tag(field.kind);
            if tag != DYNAMIC_TAG_STRING {
                return push_fixed(metadata, dynamic.name, tag, replication);
            }
            dynamic.value_tag = tag;
        }
        FieldContainer::List | FieldContainer::Set => {
            dynamic.kind = if field.container == FieldContainer::List {
                DynamicFieldKind::List
            } else {
                DynamicFieldKind::Set
            };
            (dynamic.element_tag, dynamic.element_layout) = role(field);
        }
        FieldContainer::Dictionary => {
            let [key, value] = field.children.as_slice() else {
                return Err(ScriptFieldReplicationError::DictionaryMissingChildren { field: dynamic.name });
            };
            dynamic.kind = DynamicFieldKind::Dictionary;
            (dynamic.key_tag, dynamic.key_layout) = role(key);
            (dynamic.value_tag, dynamic.value_layout) = role(value);
        }
    }
    metadata.dynamic_fields.push(dynamic);
    Ok(())
}

/// The tag and, for a struct, the flat leaf row of one collection role.
fn role(field: &ScriptFieldInfo) -> (u8, Vec<AggregateLeaf>) {
    let mut layout = Vec::new();
    if field.kind == FieldKind::Table {
        aggregate_layout(&field.children, "", &mut layout);
    }
    (field_tag(field.kind), layout)
}

/// Add one fixed-size leaf at the end of the blob.
fn push_fixed(
    metadata: &mut FieldBlobEntry,
    name: String,
    tag: u8,
    replication: ReplicationPolicy,
) -> Result<(), ScriptFieldReplicationError> {
    let size = element_fixed_size(tag).ok_or(ScriptFieldReplicationError::UnsupportedFieldTag { tag })?;
    let offset = u16::try_from(metadata.blob_size).map_err(|_| ScriptFieldReplicationError::LayoutOffsetOverflow)?;
    metadata.fields.push(FieldEntry {
        former_names: Vec::new(),
        type_tag: tag,
        replication,
        ecs_offset: offset,
        name,
    });
    metadata.blob_size = metadata
        .blob_size
        .checked_add(size as u32)
        .ok_or(ScriptFieldReplicationError::LayoutSizeOverflow)?;
    Ok(())
}

/// The flat leaf row of one struct element, paths relative to the element.
/// Registration guarantees the members hold no collection.
fn aggregate_layout(members: &[ScriptFieldInfo], prefix: &str, out: &mut Vec<AggregateLeaf>) {
    for member in members {
        let path = if prefix.is_empty() {
            member.name.clone()
        } else {
            format!("{prefix}.{}", member.name)
        };
        if member.kind == FieldKind::Table {
            aggregate_layout(&member.children, &path, out);
        } else {
            out.push(AggregateLeaf {
                path,
                tag: field_tag(member.kind),
                former_names: Vec::new(),
            });
        }
    }
}

pub fn capture_script_fields(
    world: &World,
    entity: Entity,
    entry: &ScriptTypeEntry,
    metadata: &FieldBlobEntry,
) -> Result<ScriptFieldSnapshot, ScriptFieldReplicationError> {
    let access = entry.field_access().ok_or(ScriptFieldReplicationError::NoFieldAccess)?;
    let component = entry
        .component_type_id()
        .ok_or(ScriptFieldReplicationError::ColumnNotRegistered)?;
    let values = (access.capture)(world, entity, component).map_err(ScriptFieldReplicationError::CaptureFailed)?;
    encode_field_values(metadata, values)
}

pub fn prepare_script_fields(
    world: &World,
    entity: Option<Entity>,
    entry: &ScriptTypeEntry,
    metadata: &FieldBlobEntry,
    snapshot: &ScriptFieldSnapshot,
) -> Result<PreparedScriptFields, ScriptFieldReplicationError> {
    if snapshot.fixed.len() != metadata.blob_size as usize {
        return Err(ScriptFieldReplicationError::FixedLengthMismatch {
            expected: metadata.blob_size as usize,
            actual: snapshot.fixed.len(),
        });
    }
    let mut values = blob_to_value_table(&snapshot.fixed, &metadata.fields);
    for field in &metadata.dynamic_fields {
        let value = snapshot.dynamic.get(metadata.type_id, &field.name).ok_or_else(|| {
            ScriptFieldReplicationError::MissingDynamicField {
                field: field.name.clone(),
            }
        })?;
        let decoded = dynamic_binary_to_value(&value.bytes, field).ok_or_else(|| {
            ScriptFieldReplicationError::InvalidDynamicField {
                field: field.name.clone(),
            }
        })?;
        values.insert(field.name.clone(), decoded);
    }
    let access = entry.field_access().ok_or(ScriptFieldReplicationError::NoFieldAccess)?;
    let component = entry
        .component_type_id()
        .ok_or(ScriptFieldReplicationError::ColumnNotRegistered)?;
    let payload = encode_table(&values).map_err(ScriptFieldReplicationError::EncodeTable)?;
    (access.prepare)(world, entity, component, &payload).map_err(ScriptFieldReplicationError::PrepareFailed)
}

fn encode_field_values(
    metadata: &FieldBlobEntry,
    values: ScriptFieldValues,
) -> Result<ScriptFieldSnapshot, ScriptFieldReplicationError> {
    let values: Table = values.into_iter().collect();
    let mut fixed = vec![0; metadata.blob_size as usize];
    try_apply_value_table_to_blob(&values, &metadata.fields, &mut fixed)
        .map_err(ScriptFieldReplicationError::ApplyFixedFields)?;
    let mut dynamic = DynamicScriptFields::default();
    for field in &metadata.dynamic_fields {
        if let Some(value) = dotted_value(&values, &field.name) {
            let encoded = dynamic_value_to_binary(value, field).ok_or_else(|| {
                ScriptFieldReplicationError::EncodeDynamicField {
                    field: field.name.clone(),
                }
            })?;
            dynamic.set(metadata.type_id, field.name.clone(), DynamicFieldValue::binary(encoded));
        }
    }
    Ok(ScriptFieldSnapshot { fixed, dynamic })
}

/// The value at a dotted leaf path: a literal key first, else the path's head
/// table and the rest of the path inside it.
fn dotted_value<'a>(table: &'a Table, path: &str) -> Option<&'a Value> {
    if let Some(value) = table.get(path) {
        return Some(value);
    }
    let (head, tail) = path.split_once('.')?;
    dotted_value(table.get(head)?.as_table()?, tail)
}

fn field_tag(kind: FieldKind) -> u8 {
    match kind {
        FieldKind::F32 => 0,
        FieldKind::I32 => 1,
        FieldKind::Bool => 2,
        FieldKind::F64 => 3,
        FieldKind::I64 => 4,
        FieldKind::I16 => 5,
        FieldKind::U32 => 6,
        FieldKind::U64 => 7,
        FieldKind::Vec2 => 8,
        FieldKind::Vec3 => 9,
        FieldKind::Vec4 => 10,
        FieldKind::Quat => 11,
        FieldKind::U8 => 12,
        // Rust chars are Unicode scalars, so their canonical storage is UTF-8.
        FieldKind::String | FieldKind::Char => DYNAMIC_TAG_STRING,
        FieldKind::I8 => 14,
        FieldKind::U16 => 15,
        FieldKind::AssetRef => 17,
        FieldKind::NodeRef => 18,
        // Rust enums are stored by member name, which the field reader accepts
        // alongside the integer C# stores.
        FieldKind::Enum => DYNAMIC_TAG_STRING,
        FieldKind::Table => DYNAMIC_TAG_AGGREGATE,
    }
}
