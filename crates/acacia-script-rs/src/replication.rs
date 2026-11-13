use alloc::{format, string::String, vec, vec::Vec};

use acacia_binary::Table;
use acacia_binary::binary_value::encode_table;
use acacia_ecs::{Entity, World};
use acacia_scripting_core::field_map::{
    DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
    FieldEntry, blob_to_value_table, dynamic_binary_to_value, dynamic_value_to_binary,
    element_fixed_size, seal_script_layout_fingerprint, try_apply_value_table_to_blob,
};
use acacia_scripting_core::{DynamicFieldValue, DynamicScriptFields};

use crate::{FieldKind, ScriptFieldValues, ScriptTypeEntry, field_access::PreparedScriptFields};

use acacia_scripting_core::ScriptFieldSnapshot;

/// Compile native declarations into the same canonical field metadata used by C#.
pub fn script_field_metadata(entry: &ScriptTypeEntry) -> Result<FieldBlobEntry, String> {
    let mut metadata = FieldBlobEntry {
        type_id: entry.type_id().0,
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
        let tag = field_tag(field.kind);
        if field.list || tag == DYNAMIC_TAG_STRING {
            metadata.dynamic_fields.push(DynamicFieldEntry {
                former_names: Vec::new(),
                kind: if field.list {
                    DynamicFieldKind::List
                } else {
                    DynamicFieldKind::Scalar
                },
                replication: field.replication,
                element_tag: if field.list { tag } else { 0 },
                key_tag: 0,
                value_tag: if field.list { 0 } else { tag },
                name: field.name.clone(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            });
        } else {
            let size = element_fixed_size(tag)
                .ok_or_else(|| format!("unsupported field kind {:?}", field.kind))?;
            let offset = u16::try_from(metadata.blob_size)
                .map_err(|_| "native script field layout exceeds u16 offsets")?;
            metadata.fields.push(FieldEntry {
                former_names: Vec::new(),
                type_tag: tag,
                replication: field.replication,
                ecs_offset: offset,
                name: field.name.clone(),
            });
            metadata.blob_size = metadata
                .blob_size
                .checked_add(size as u32)
                .ok_or("native script field layout overflows u32")?;
        }
    }
    let defaults = entry
        .fields()
        .iter()
        .filter_map(|field| {
            field
                .default
                .clone()
                .map(|value| (field.name.clone(), value))
        })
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
    seal_script_layout_fingerprint(metadata)
}

pub fn capture_script_fields(
    world: &World,
    entity: Entity,
    entry: &ScriptTypeEntry,
    metadata: &FieldBlobEntry,
) -> Result<ScriptFieldSnapshot, String> {
    let access = entry
        .field_access()
        .ok_or("native script has no field access bindings")?;
    let component = entry
        .component_type_id()
        .ok_or("native script column is not registered")?;
    let values = (access.capture)(world, entity, component)
        .map_err(|error| format!("native field capture failed: {error:?}"))?;
    encode_field_values(metadata, values)
}

pub fn prepare_script_fields(
    world: &World,
    entity: Option<Entity>,
    entry: &ScriptTypeEntry,
    metadata: &FieldBlobEntry,
    snapshot: &ScriptFieldSnapshot,
) -> Result<PreparedScriptFields, String> {
    if snapshot.fixed.len() != metadata.blob_size as usize {
        return Err("native script fixed fields have the wrong length".into());
    }
    let mut values = blob_to_value_table(&snapshot.fixed, &metadata.fields);
    for field in &metadata.dynamic_fields {
        let value = snapshot
            .dynamic
            .get(metadata.type_id, &field.name)
            .ok_or_else(|| format!("missing dynamic field {}", field.name))?;
        let decoded = dynamic_binary_to_value(&value.bytes, field)
            .ok_or_else(|| format!("invalid dynamic field {}", field.name))?;
        values.insert(field.name.clone(), decoded);
    }
    let access = entry
        .field_access()
        .ok_or("native script has no field access bindings")?;
    let component = entry
        .component_type_id()
        .ok_or("native script column is not registered")?;
    let payload = encode_table(&values)
        .map_err(|error| format!("native fields cannot be encoded: {error}"))?;
    (access.prepare)(world, entity, component, &payload)
        .map_err(|error| format!("native field preparation failed: {error:?}"))
}

fn encode_field_values(
    metadata: &FieldBlobEntry,
    values: ScriptFieldValues,
) -> Result<ScriptFieldSnapshot, String> {
    let values: Table = values.into_iter().collect();
    let mut fixed = vec![0; metadata.blob_size as usize];
    try_apply_value_table_to_blob(&values, &metadata.fields, &mut fixed)?;
    let mut dynamic = DynamicScriptFields::default();
    for field in &metadata.dynamic_fields {
        if let Some(value) = values.get(&field.name) {
            let encoded = dynamic_value_to_binary(value, field)
                .ok_or_else(|| format!("cannot encode native field {}", field.name))?;
            dynamic.set(
                metadata.type_id,
                field.name.clone(),
                DynamicFieldValue::binary(encoded),
            );
        }
    }
    Ok(ScriptFieldSnapshot { fixed, dynamic })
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
    }
}
