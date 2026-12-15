use crate::script_reference_fields::{
    ScriptReferenceField, ScriptReferenceFieldRegistry, ScriptReferenceFieldShape, ScriptReferenceRegistryError,
    ScriptReferenceValueShape,
};

use super::field_ids::{DeterministicFieldIds, FieldIdError, FieldStorage};
use super::resource::FieldMapResource;
use super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldMapMetadata, ReferenceBinding, ReferenceContract,
    ReferenceFieldRole, ReplicationPolicy, SerializedTypeOwnerKind,
};

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum FieldMapLayoutError {
    #[error("invalid network field IDs: {0}")]
    InvalidFieldIds(#[from] FieldIdError),
    #[error("{what} exceeds u32")]
    CountExceedsU32 { what: &'static str },
    #[error("{storage} network field {name} is absent")]
    AbsentField { storage: &'static str, name: String },
    #[error("network field {field} enables prediction or interpolation without replication")]
    InvalidReplicationPolicy { field: String },
    #[error("network field {field} interpolation requires a float, vector, or quaternion")]
    InvalidInterpolationType { field: String },
    #[error("network field {field} interpolation requires fixed scalar storage")]
    DynamicInterpolationUnsupported { field: String },
    #[error("network RID field {owner_type_id:#018x}.{field} has no reference binding")]
    MissingNetworkBinding { owner_type_id: u64, field: String },
    #[error("network RID field {field} has an invalid contract ID")]
    InvalidNetworkContractId { field: String },
    #[error("canonical network schema produced reserved ID zero")]
    ReservedZeroNetworkSchemaId,
    #[error("script type {type_id:#018x} field {field:?} has unsupported fixed tag {tag}")]
    UnsupportedFixedTag { type_id: u64, field: String, tag: u8 },
    #[error("script type {type_id:#018x} produced reserved zero packet layout ID")]
    ReservedZeroPacketLayoutId { type_id: u64 },
    #[error("script packet field {field:?} contains a RID dictionary key")]
    ScriptRidDictionaryKey { field: String },
    #[error("reference type {owner_type_id:#018x} field {field:?} contains a RID dictionary key")]
    ReferenceRidDictionaryKey { owner_type_id: u64, field: String },
    #[error("reference type {owner_type_id:#018x} field {field:?} is missing its RID contract binding")]
    MissingReferenceBinding { owner_type_id: u64, field: String },
    #[error("reference type {owner_type_id:#018x} field {field:?} binds absent contract {contract_id}")]
    AbsentReferenceContract {
        owner_type_id: u64,
        field: String,
        contract_id: u16,
    },
    #[error("reference fixture type {type_id:#018x} is absent from its metadata resource")]
    AbsentReferenceFixtureType { type_id: u64 },
    #[error("canonical field-map fixture produced reserved fingerprint zero")]
    ReservedZeroFingerprint,
    #[error("distinct canonical fixture layouts collide at fingerprint {fingerprint:#018x}")]
    FingerprintCollision { fingerprint: u64 },
    #[error("reference type {full_name:?} produced reserved zero layout fingerprint")]
    ReservedZeroReferenceFingerprint { full_name: String },
    #[error("distinct canonical reference layouts collide at fingerprint {fingerprint:#018x}")]
    ReferenceFingerprintCollision { fingerprint: u64 },
}

pub fn replace_script_reference_fields(
    registry: &mut ScriptReferenceFieldRegistry,
    previous: Option<&FieldMapResource>,
    next: &FieldMapResource,
) -> Result<(), ScriptReferenceRegistryError> {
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
            DynamicFieldKind::Scalar => {
                ScriptReferenceFieldShape::Value(script_reference_value_shape(field.value_tag, &field.value_layout)?)
            }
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

pub(super) fn script_reference_shape_for_dynamic_field(field: &DynamicFieldEntry) -> Option<ScriptReferenceFieldShape> {
    match field.kind {
        DynamicFieldKind::Scalar => Some(ScriptReferenceFieldShape::Value(script_reference_value_shape(
            field.value_tag,
            &field.value_layout,
        )?)),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            Some(ScriptReferenceFieldShape::Sequence(script_reference_value_shape(
                field.element_tag,
                &field.element_layout,
            )?))
        }
        DynamicFieldKind::Dictionary => {
            let key = script_reference_value_shape(field.key_tag, &field.key_layout);
            let value = script_reference_value_shape(field.value_tag, &field.value_layout);
            (key.is_some() || value.is_some()).then_some(ScriptReferenceFieldShape::Dictionary { key, value })
        }
    }
}

fn script_reference_value_shape(tag: u8, layout: &[AggregateLeaf]) -> Option<ScriptReferenceValueShape> {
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

/// Recompute the canonical script packet layout fingerprint for one entry.
/// Writers and synthetic fixtures use this to seal metadata before shipping it;
/// runtime readers still require and validate the shipped value.
pub fn canonical_script_layout_fingerprint(entry: &FieldBlobEntry) -> Result<u64, FieldMapLayoutError> {
    crate::reference_table::fingerprints::script_packet_layout_fingerprint(entry).map(|(fingerprint, _)| fingerprint)
}

pub fn canonical_network_schema_id(entry: &FieldBlobEntry) -> Result<u64, FieldMapLayoutError> {
    canonical_network_schema_id_with_contracts(entry, &[], &[])
}

pub(crate) fn canonical_network_schema_id_with_contracts(
    entry: &FieldBlobEntry,
    contracts: &[ReferenceContract],
    bindings: &[ReferenceBinding],
) -> Result<u64, FieldMapLayoutError> {
    let assignments = DeterministicFieldIds::from_blob(entry)?;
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
    push_network_string(&mut signature, "acacia-script-network-schema")?;
    signature.extend_from_slice(
        &u32::try_from(selected_count)
            .map_err(|_| FieldMapLayoutError::CountExceedsU32 {
                what: "network field count",
            })?
            .to_le_bytes(),
    );
    for assignment in assignments.assignments() {
        match assignment.storage {
            FieldStorage::Fixed => {
                let field = entry
                    .fields
                    .iter()
                    .find(|field| field.name == assignment.canonical_name)
                    .ok_or_else(|| FieldMapLayoutError::AbsentField {
                        storage: "fixed",
                        name: assignment.canonical_name.clone(),
                    })?;
                validate_network_policy(&assignment.canonical_name, field.replication)?;
                if field.replication.interpolate && !matches!(field.type_tag, 0 | 3 | 8..=11) {
                    return Err(FieldMapLayoutError::InvalidInterpolationType {
                        field: field.name.clone(),
                    });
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
                    .ok_or_else(|| FieldMapLayoutError::AbsentField {
                        storage: "dynamic",
                        name: assignment.canonical_name.clone(),
                    })?;
                validate_network_policy(&assignment.canonical_name, field.replication)?;
                if !field.replication.replicated {
                    continue;
                }
                signature.extend_from_slice(&assignment.id.to_le_bytes());
                if field.replication.interpolate {
                    return Err(FieldMapLayoutError::DynamicInterpolationUnsupported {
                        field: field.name.clone(),
                    });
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
        return Err(FieldMapLayoutError::ReservedZeroNetworkSchemaId);
    }
    Ok(id)
}

fn validate_network_policy(field_name: &str, policy: ReplicationPolicy) -> Result<(), FieldMapLayoutError> {
    if (policy.predict || policy.interpolate) && !policy.replicated {
        return Err(FieldMapLayoutError::InvalidReplicationPolicy {
            field: field_name.to_owned(),
        });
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
) -> Result<(), FieldMapLayoutError> {
    let mut leaves = layout.iter().collect::<Vec<_>>();
    leaves.sort_by(|left, right| {
        left.path
            .encode_utf16()
            .cmp(right.path.encode_utf16())
            .then_with(|| left.tag.cmp(&right.tag))
    });
    output.extend_from_slice(
        &u32::try_from(leaves.len())
            .map_err(|_| FieldMapLayoutError::CountExceedsU32 {
                what: "network aggregate leaf count",
            })?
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
) -> Result<(), FieldMapLayoutError> {
    let binding = bindings
        .iter()
        .find(|binding| {
            binding.owner_kind == SerializedTypeOwnerKind::Script
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && &binding.role == role
        })
        .ok_or_else(|| FieldMapLayoutError::MissingNetworkBinding {
            owner_type_id,
            field: field_name.to_owned(),
        })?;
    let contract =
        contracts
            .get(binding.contract_id.0 as usize)
            .ok_or_else(|| FieldMapLayoutError::InvalidNetworkContractId {
                field: field_name.to_owned(),
            })?;
    push_network_string(output, &contract.declared_type)?;
    let mut implementers = contract.implementers.iter().collect::<Vec<_>>();
    implementers.sort_by(|left, right| left.full_name.encode_utf16().cmp(right.full_name.encode_utf16()));
    output.extend_from_slice(
        &u32::try_from(implementers.len())
            .map_err(|_| FieldMapLayoutError::CountExceedsU32 {
                what: "network contract implementer count",
            })?
            .to_le_bytes(),
    );
    for implementer in implementers {
        push_network_string(output, &implementer.full_name)?;
        output.extend_from_slice(&implementer.type_id.to_le_bytes());
    }
    Ok(())
}

fn push_network_string(output: &mut Vec<u8>, value: &str) -> Result<(), FieldMapLayoutError> {
    let bytes = value.as_bytes();
    output.extend_from_slice(
        &u32::try_from(bytes.len())
            .map_err(|_| FieldMapLayoutError::CountExceedsU32 {
                what: "network schema string",
            })?
            .to_le_bytes(),
    );
    output.extend_from_slice(bytes);
    Ok(())
}

/// Seal a newly constructed script entry with its canonical identities.
pub fn seal_script_layout_fingerprint(mut entry: FieldBlobEntry) -> Result<FieldBlobEntry, FieldMapLayoutError> {
    entry.layout_fingerprint = canonical_script_layout_fingerprint(&entry)?;
    entry.network_schema_id = canonical_network_schema_id(&entry)?;
    Ok(entry)
}

/// Seal every script and reference owner in one complete metadata document.
/// Reference fingerprints require the document's normalized contracts and
/// bindings, so they cannot be computed from an isolated field blob.
pub fn seal_field_map_metadata_layout_fingerprints(
    mut metadata: FieldMapMetadata,
) -> Result<FieldMapMetadata, FieldMapLayoutError> {
    let mut signatures = std::collections::HashMap::<u64, Vec<u8>>::new();
    for entry in &mut metadata.script_types {
        let (fingerprint, signature) = crate::reference_table::fingerprints::script_packet_layout_fingerprint(entry)?;
        record_fixture_layout_signature(&mut signatures, fingerprint, signature)?;
        entry.layout_fingerprint = fingerprint;
    }

    let contracts = metadata.reference_contracts.clone();
    let bindings = metadata.reference_bindings.clone();
    for entry in &mut metadata.script_types {
        entry.network_schema_id = canonical_network_schema_id_with_contracts(entry, &contracts, &bindings)?;
    }

    let resource = FieldMapResource::from_metadata(metadata.clone());
    for entry in &mut metadata.reference_types {
        let source = resource.reference_type_by_id(entry.field_blob.type_id).ok_or(
            FieldMapLayoutError::AbsentReferenceFixtureType {
                type_id: entry.field_blob.type_id,
            },
        )?;
        let (layout_id, signature) =
            crate::reference_table::fingerprints::reference_layout_fingerprint(&resource, source)?;
        record_fixture_layout_signature(&mut signatures, layout_id.value(), signature)?;
        entry.field_blob.layout_fingerprint = layout_id.value();
        entry.field_blob.network_schema_id = 0;
    }
    Ok(metadata)
}

fn record_fixture_layout_signature(
    signatures: &mut std::collections::HashMap<u64, Vec<u8>>,
    fingerprint: u64,
    signature: Vec<u8>,
) -> Result<(), FieldMapLayoutError> {
    if fingerprint == 0 {
        return Err(FieldMapLayoutError::ReservedZeroFingerprint);
    }
    if let Some(previous) = signatures.get(&fingerprint) {
        if previous != &signature {
            return Err(FieldMapLayoutError::FingerprintCollision { fingerprint });
        }
    } else {
        signatures.insert(fingerprint, signature);
    }
    Ok(())
}
