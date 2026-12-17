//! Writes a compiled script `field_map.bin` for tests, the file the C# build
//! emits beside the behaviour manifest.

use std::path::Path;

use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, FIELD_MAP_VERSION, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldMapMetadata, ReferenceBinding,
    ReferenceFieldRole, SerializedTypeOwnerKind, reflection::seal_field_map_metadata_layout_fingerprints,
};

const FIELD_MAP_MAGIC: &[u8; 4] = b"ACSF";
const NO_REFERENCE_CONTRACT: u16 = u16::MAX;

/// Seal `metadata`'s layout fingerprints and write it as `field_map.bin` in
/// `scripts_dir`.
///
/// The writer covers what the editor tests need: script and reference types
/// without dynamic fields, whose fixed fields are `i32`, or reference RIDs
/// on script types with a `Fixed` binding to a contract. A fixture outside
/// that panics rather than writing a file the loader would read differently.
pub(super) fn write_field_map(scripts_dir: &Path, metadata: FieldMapMetadata) {
    let metadata = seal_field_map_metadata_layout_fingerprints(metadata).unwrap();

    let mut data = FIELD_MAP_MAGIC.to_vec();
    data.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    data.extend_from_slice(&u16::try_from(metadata.reference_contracts.len()).unwrap().to_le_bytes());
    for contract in &metadata.reference_contracts {
        write_string(&mut data, &contract.declared_type);
        data.extend_from_slice(&u16::try_from(contract.implementers.len()).unwrap().to_le_bytes());
        for implementer in &contract.implementers {
            write_string(&mut data, &implementer.full_name);
            data.extend_from_slice(&implementer.type_id.to_le_bytes());
        }
    }
    data.extend_from_slice(&u16::try_from(metadata.script_types.len()).unwrap().to_le_bytes());
    for entry in &metadata.script_types {
        write_entry(&mut data, entry, &metadata.reference_bindings);
    }
    data.extend_from_slice(&u16::try_from(metadata.reference_types.len()).unwrap().to_le_bytes());
    for reference in &metadata.reference_types {
        assert!(reference.factory_eligible);
        write_string(&mut data, &reference.full_name);
        data.push(1);
        write_entry(&mut data, &reference.field_blob, &[]);
    }
    std::fs::write(scripts_dir.join("field_map.bin"), data).unwrap();
}

fn write_entry(data: &mut Vec<u8>, entry: &FieldBlobEntry, bindings: &[ReferenceBinding]) {
    assert!(entry.dynamic_fields.is_empty() && entry.dynamic_defaults.is_empty());
    data.extend_from_slice(&entry.type_id.to_le_bytes());
    data.extend_from_slice(&entry.layout_fingerprint.to_le_bytes());
    data.extend_from_slice(&entry.network_schema_id.to_le_bytes());
    data.extend_from_slice(&entry.blob_size.to_le_bytes());
    data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
    data.extend_from_slice(&u16::try_from(entry.fields.len()).unwrap().to_le_bytes());
    let mut defaults = serde_json::Map::new();
    for field in &entry.fields {
        assert!(field.former_names.is_empty());
        data.push(field.type_tag);
        data.push(field.replication.wire_bits());
        let contract = match field.type_tag {
            DYNAMIC_TAG_I32 => NO_REFERENCE_CONTRACT,
            FIELD_TAG_REFERENCE_RID => {
                bindings
                    .iter()
                    .find(|binding| {
                        binding.owner_kind == SerializedTypeOwnerKind::Script
                            && binding.owner_type_id == entry.type_id
                            && binding.field_name == field.name
                            && binding.role == ReferenceFieldRole::Fixed
                    })
                    .expect("a reference RID field needs a fixed binding")
                    .contract_id
                    .0
            }
            tag => panic!("field tag {tag} is outside the test writer"),
        };
        data.extend_from_slice(&contract.to_le_bytes());
        data.extend_from_slice(&field.ecs_offset.to_le_bytes());
        write_string(data, &field.name);
        data.extend_from_slice(&0u16.to_le_bytes());
        let offset = usize::from(field.ecs_offset);
        let default = if field.type_tag == DYNAMIC_TAG_I32 {
            let bytes: [u8; 4] = entry.default_blob[offset..offset + 4].try_into().unwrap();
            i32::from_le_bytes(bytes).into()
        } else {
            serde_json::Value::Null
        };
        defaults.insert(field.name.clone(), default);
    }
    data.extend_from_slice(&0u16.to_le_bytes());
    let defaults = serde_json::to_vec(&defaults).unwrap();
    data.extend_from_slice(&u32::try_from(defaults.len()).unwrap().to_le_bytes());
    data.extend_from_slice(&defaults);
}

fn write_string(data: &mut Vec<u8>, value: &str) {
    data.extend_from_slice(&u16::try_from(value.len()).unwrap().to_le_bytes());
    data.extend_from_slice(value.as_bytes());
}
