//! Loader for the strict v1 `field_map.bin` metadata emitted from shipped woven
//! IL. Each entry describes a script type's ECS-backed serialized field blob
//! layout and its canonical layout fingerprint.
//!
//! The implementation is split by concern into focused submodules; this
//! entrypoint wires them together and defines the public field-map surface.
//!
//! - [`types`]: value types, tag constants, format version, and `u64` helpers.
//! - [`container`]: the `ACSF` header + blob-table parser (`load`/`parse_field_map`).
//! - [`fixed_blob`]: fixed-layout blob <-> Acacia values.
//! - [`dynamic_field`]: variable-size field wire format <-> Acacia values.
//! - [`array_element`]: in-place element access over the array/list payload.
//! - [`hash_collection`]: indexed dictionary/hash-set payload access.
//! - [`cursor`]: little-endian byte-cursor primitives.
//! - [`resource`]: the ECS `FieldMapResource` world resource.

#[path = "field_map/array_element.rs"]
mod array_element;
#[path = "field_map/authored_normalization.rs"]
mod authored_normalization;
#[path = "field_map/container.rs"]
mod container;
#[path = "field_map/cursor.rs"]
mod cursor;
#[path = "field_map/dynamic_field.rs"]
mod dynamic_field;
#[path = "field_map/fixed_blob.rs"]
mod fixed_blob;
#[path = "field_map/hash_collection.rs"]
mod hash_collection;
#[path = "field_map/resource.rs"]
mod resource;
#[path = "field_map/types.rs"]
mod types;

#[cfg(test)]
#[path = "tests/field_map/mod.rs"]
mod tests;

pub use types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32,
    DYNAMIC_TAG_F64, DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64,
    DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_MAP_V1,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry,
    FieldMapMetadata, MAX_REFERENCE_RID, ReferenceBinding, ReferenceContract, ReferenceContractId,
    ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy,
    SerializedTypeOwnerKind,
};

pub use container::{load_field_map, parse_field_map};

pub use authored_normalization::canonicalize_authored_script_table;

pub use fixed_blob::{
    apply_value_table_to_blob, blob_to_value_table, try_apply_value_table_to_blob,
    value_table_to_blob,
};

pub use dynamic_field::{
    dynamic_binary_to_value, dynamic_value_to_binary, remap_dynamic_node_refs,
    validate_dynamic_field_payload, validate_dynamic_role_payload,
};

pub use hash_collection::{DictionaryUpsertOutcome, HashCollectionError};

pub(crate) use hash_collection::{
    HashCollectionIndex, HashCollectionSpec, build_hash_collection_index, validate_standalone,
};

pub use array_element::{
    array_get_element, array_get_element_slice, array_insert_element, array_len,
    array_remove_element, array_set_element, element_fixed_size,
};

pub use resource::{FieldMapResource, load_named_field_map, parse_named_field_map};

use crate::script_reference_fields::{
    ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape,
    ScriptReferenceValueShape,
};

pub fn replace_script_reference_fields(
    registry: &mut ScriptReferenceFieldRegistry,
    previous: Option<&FieldMapResource>,
    next: &FieldMapResource,
) -> Result<(), String> {
    let mut replacement = registry.clone();
    if let Some(previous) = previous {
        for script_name in previous.script_names() {
            replacement.remove_script(script_name);
        }
    }
    for (script_name, entry) in next.named_script_types() {
        replacement.register_script(script_name, script_reference_fields(entry))?;
    }
    *registry = replacement;
    Ok(())
}

fn script_reference_fields(entry: &FieldBlobEntry) -> Vec<ScriptReferenceField> {
    let mut fields = entry
        .fields
        .iter()
        .filter(|field| field.type_tag == FIELD_TAG_NODE_REF)
        .map(|field| ScriptReferenceField::direct(field.name.clone()))
        .collect::<Vec<_>>();

    fields.extend(entry.dynamic_fields.iter().filter_map(|field| {
        let shape = match field.kind {
            DynamicFieldKind::Scalar => ScriptReferenceFieldShape::Value(
                script_reference_value_shape(field.value_tag, &field.value_layout)?,
            ),
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
                ScriptReferenceFieldShape::Sequence(script_reference_value_shape(
                    field.element_tag,
                    &field.element_layout,
                )?)
            }
            DynamicFieldKind::Dictionary => {
                let key = script_reference_value_shape(field.key_tag, &field.key_layout);
                let value = script_reference_value_shape(field.value_tag, &field.value_layout);
                if key.is_none() && value.is_none() {
                    return None;
                }
                ScriptReferenceFieldShape::Dictionary { key, value }
            }
        };
        Some(ScriptReferenceField {
            name: field.name.clone(),
            shape,
        })
    }));
    fields
}

pub(super) fn script_reference_shape_for_dynamic_field(
    field: &DynamicFieldEntry,
) -> Option<ScriptReferenceFieldShape> {
    match field.kind {
        DynamicFieldKind::Scalar => Some(ScriptReferenceFieldShape::Value(
            script_reference_value_shape(field.value_tag, &field.value_layout)?,
        )),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            Some(ScriptReferenceFieldShape::Sequence(
                script_reference_value_shape(field.element_tag, &field.element_layout)?,
            ))
        }
        DynamicFieldKind::Dictionary => {
            let key = script_reference_value_shape(field.key_tag, &field.key_layout);
            let value = script_reference_value_shape(field.value_tag, &field.value_layout);
            (key.is_some() || value.is_some())
                .then_some(ScriptReferenceFieldShape::Dictionary { key, value })
        }
    }
}

fn script_reference_value_shape(
    tag: u8,
    layout: &[AggregateLeaf],
) -> Option<ScriptReferenceValueShape> {
    if tag == FIELD_TAG_NODE_REF {
        return Some(ScriptReferenceValueShape::Direct);
    }
    if tag != DYNAMIC_TAG_AGGREGATE {
        return None;
    }
    let paths = layout
        .iter()
        .filter(|leaf| leaf.tag == FIELD_TAG_NODE_REF)
        .map(|leaf| leaf.path.clone())
        .collect::<Vec<_>>();
    (!paths.is_empty()).then_some(ScriptReferenceValueShape::Nested(paths))
}

/// Recompute the canonical v1 script packet layout fingerprint for one entry.
/// Writers and synthetic fixtures use this to seal metadata before shipping it;
/// runtime readers still require and validate the shipped value.
pub fn canonical_script_layout_fingerprint(entry: &FieldBlobEntry) -> Result<u64, String> {
    crate::reference_table::script_packet_layout_fingerprint(entry)
        .map(|(fingerprint, _)| fingerprint)
}

pub fn canonical_network_schema_id(entry: &FieldBlobEntry) -> Result<u64, String> {
    canonical_network_schema_id_with_contracts(entry, &[], &[])
}

pub(crate) fn canonical_network_schema_id_with_contracts(
    entry: &FieldBlobEntry,
    contracts: &[ReferenceContract],
    bindings: &[ReferenceBinding],
) -> Result<u64, String> {
    use crate::script_packet::revision::{DeterministicFieldIds, FieldStorage};

    let assignments = DeterministicFieldIds::from_blob(entry)
        .map_err(|error| format!("invalid network field IDs: {error}"))?;
    let selected_count = assignments
        .assignments()
        .iter()
        .filter(|assignment| match assignment.storage {
            FieldStorage::Fixed => entry
                .fields
                .iter()
                .find(|field| field.name == assignment.canonical_name)
                .is_some_and(|field| field.replication.replicated),
            FieldStorage::Dynamic => entry
                .dynamic_fields
                .iter()
                .find(|field| field.name == assignment.canonical_name)
                .is_some_and(|field| field.replication.replicated),
        })
        .count();
    if selected_count == 0 {
        return Ok(0);
    }

    let mut signature = Vec::new();
    push_network_string(&mut signature, "acacia-script-network-schema-v1")?;
    signature.extend_from_slice(
        &u32::try_from(selected_count)
            .map_err(|_| "network field count exceeds u32".to_owned())?
            .to_le_bytes(),
    );
    for assignment in assignments.assignments() {
        match assignment.storage {
            FieldStorage::Fixed => {
                let field = entry
                    .fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| {
                        format!(
                            "fixed network field {} is absent",
                            assignment.canonical_name
                        )
                    })?;
                validate_network_policy(&assignment.canonical_name, field.replication)?;
                if field.replication.interpolate && !matches!(field.type_tag, 0 | 3 | 8..=11) {
                    return Err(format!(
                        "network field {} interpolation requires a float, vector, or quaternion",
                        field.name
                    ));
                }
                if !field.replication.replicated {
                    continue;
                }
                signature.extend_from_slice(&assignment.id.to_le_bytes());
                signature.push(0);
                signature.push(field.replication.wire_bits());
                signature.push(field.type_tag);
                if field.type_tag == FIELD_TAG_REFERENCE_RID {
                    push_network_contract(
                        &mut signature,
                        entry.type_id,
                        &field.name,
                        &ReferenceFieldRole::Fixed,
                        contracts,
                        bindings,
                    )?;
                }
            }
            FieldStorage::Dynamic => {
                let field = entry
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| {
                        format!(
                            "dynamic network field {} is absent",
                            assignment.canonical_name
                        )
                    })?;
                validate_network_policy(&assignment.canonical_name, field.replication)?;
                if !field.replication.replicated {
                    continue;
                }
                signature.extend_from_slice(&assignment.id.to_le_bytes());
                if field.replication.interpolate {
                    return Err(format!(
                        "network field {} interpolation requires fixed scalar storage",
                        field.name
                    ));
                }
                signature.push(1);
                signature.push(field.replication.wire_bits());
                signature.push(field.kind as u8);
                signature.push(field.element_tag);
                signature.push(field.key_tag);
                signature.push(field.value_tag);
                push_network_aggregate_layout(
                    &mut signature,
                    entry.type_id,
                    field,
                    DynamicReferenceRole::Element,
                    &field.element_layout,
                    contracts,
                    bindings,
                )?;
                push_network_aggregate_layout(
                    &mut signature,
                    entry.type_id,
                    field,
                    DynamicReferenceRole::Value,
                    &field.key_layout,
                    contracts,
                    bindings,
                )?;
                push_network_aggregate_layout(
                    &mut signature,
                    entry.type_id,
                    field,
                    DynamicReferenceRole::Value,
                    &field.value_layout,
                    contracts,
                    bindings,
                )?;
                let direct_role = match field.kind {
                    DynamicFieldKind::Scalar | DynamicFieldKind::Dictionary
                        if field.value_tag == FIELD_TAG_REFERENCE_RID =>
                    {
                        Some(DynamicReferenceRole::Value)
                    }
                    DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set
                        if field.element_tag == FIELD_TAG_REFERENCE_RID =>
                    {
                        Some(DynamicReferenceRole::Element)
                    }
                    _ => None,
                };
                if let Some(role) = direct_role {
                    push_network_contract(
                        &mut signature,
                        entry.type_id,
                        &field.name,
                        &ReferenceFieldRole::Dynamic {
                            role,
                            aggregate_path: None,
                        },
                        contracts,
                        bindings,
                    )?;
                }
            }
        }
    }
    let id = xxhash_rust::xxh64::xxh64(&signature, 0);
    if id == 0 {
        return Err("canonical network schema produced reserved ID zero".to_owned());
    }
    Ok(id)
}

fn validate_network_policy(field_name: &str, policy: ReplicationPolicy) -> Result<(), String> {
    if (policy.predict || policy.interpolate) && !policy.replicated {
        return Err(format!(
            "network field {field_name} enables prediction or interpolation without replication"
        ));
    }
    Ok(())
}

fn push_network_aggregate_layout(
    output: &mut Vec<u8>,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    layout: &[AggregateLeaf],
    contracts: &[ReferenceContract],
    bindings: &[ReferenceBinding],
) -> Result<(), String> {
    let mut leaves = layout.iter().collect::<Vec<_>>();
    leaves.sort_by(|left, right| {
        left.path
            .encode_utf16()
            .cmp(right.path.encode_utf16())
            .then_with(|| left.tag.cmp(&right.tag))
    });
    output.extend_from_slice(
        &u32::try_from(leaves.len())
            .map_err(|_| "network aggregate leaf count exceeds u32".to_owned())?
            .to_le_bytes(),
    );
    for leaf in leaves {
        push_network_string(output, &leaf.path)?;
        output.push(leaf.tag);
        if leaf.tag == FIELD_TAG_REFERENCE_RID {
            push_network_contract(
                output,
                owner_type_id,
                &field.name,
                &ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: Some(leaf.path.clone()),
                },
                contracts,
                bindings,
            )?;
        }
    }
    Ok(())
}

fn push_network_contract(
    output: &mut Vec<u8>,
    owner_type_id: u64,
    field_name: &str,
    role: &ReferenceFieldRole,
    contracts: &[ReferenceContract],
    bindings: &[ReferenceBinding],
) -> Result<(), String> {
    let binding = bindings
        .iter()
        .find(|binding| {
            binding.owner_kind == SerializedTypeOwnerKind::Script
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && &binding.role == role
        })
        .ok_or_else(|| {
            format!("network RID field {owner_type_id:#018x}.{field_name} has no reference binding")
        })?;
    let contract = contracts
        .get(binding.contract_id.0 as usize)
        .ok_or_else(|| format!("network RID field {field_name} has an invalid contract ID"))?;
    push_network_string(output, &contract.declared_type)?;
    let mut implementers = contract.implementers.iter().collect::<Vec<_>>();
    implementers.sort_by(|left, right| {
        left.full_name
            .encode_utf16()
            .cmp(right.full_name.encode_utf16())
    });
    output.extend_from_slice(
        &u32::try_from(implementers.len())
            .map_err(|_| "network contract implementer count exceeds u32".to_owned())?
            .to_le_bytes(),
    );
    for implementer in implementers {
        push_network_string(output, &implementer.full_name)?;
        output.extend_from_slice(&implementer.type_id.to_le_bytes());
    }
    Ok(())
}

fn push_network_string(output: &mut Vec<u8>, value: &str) -> Result<(), String> {
    let bytes = value.as_bytes();
    output.extend_from_slice(
        &u32::try_from(bytes.len())
            .map_err(|_| "network schema string exceeds u32".to_owned())?
            .to_le_bytes(),
    );
    output.extend_from_slice(bytes);
    Ok(())
}

/// Seal a newly constructed script entry with its canonical v1 identities.
pub fn seal_script_layout_fingerprint(mut entry: FieldBlobEntry) -> Result<FieldBlobEntry, String> {
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry)?;
    entry.network_schema_id = canonical_network_schema_id(&entry)?;
    Ok(entry)
}

/// Seal every script and reference owner in one complete v1 metadata document.
/// Reference fingerprints require the document's normalized contracts and
/// bindings, so they cannot be computed from an isolated field blob.
pub fn seal_field_map_metadata_layout_fingerprints(
    mut metadata: FieldMapMetadata,
) -> Result<FieldMapMetadata, String> {
    let mut signatures = std::collections::HashMap::<u64, Vec<u8>>::new();
    for entry in &mut metadata.script_types {
        let (fingerprint, signature) =
            crate::reference_table::script_packet_layout_fingerprint(entry)?;
        record_fixture_layout_signature(&mut signatures, fingerprint, signature)?;
        entry.layout_fingerprint = fingerprint;
    }

    let contracts = metadata.reference_contracts.clone();
    let bindings = metadata.reference_bindings.clone();
    for entry in &mut metadata.script_types {
        entry.network_schema_id =
            canonical_network_schema_id_with_contracts(entry, &contracts, &bindings)?;
    }

    let resource = FieldMapResource::from_metadata(metadata.clone());
    for entry in &mut metadata.reference_types {
        let source = resource
            .reference_type_by_id(entry.field_blob.type_id)
            .ok_or_else(|| {
                format!(
                    "reference fixture type {:#018x} is absent from its metadata resource",
                    entry.field_blob.type_id
                )
            })?;
        let (layout_id, signature) =
            crate::reference_table::reference_layout_fingerprint(&resource, source)?;
        record_fixture_layout_signature(&mut signatures, layout_id.get(), signature)?;
        entry.field_blob.layout_fingerprint = layout_id.get();
        entry.field_blob.network_schema_id = 0;
    }
    Ok(metadata)
}

fn record_fixture_layout_signature(
    signatures: &mut std::collections::HashMap<u64, Vec<u8>>,
    fingerprint: u64,
    signature: Vec<u8>,
) -> Result<(), String> {
    if fingerprint == 0 {
        return Err("canonical field-map fixture produced reserved fingerprint zero".to_owned());
    }
    if let Some(previous) = signatures.get(&fingerprint) {
        if previous != &signature {
            return Err(format!(
                "distinct canonical fixture layouts collide at fingerprint {fingerprint:#018x}"
            ));
        }
    } else {
        signatures.insert(fingerprint, signature);
    }
    Ok(())
}
