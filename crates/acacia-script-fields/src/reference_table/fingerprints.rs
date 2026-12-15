use std::collections::HashMap;

use crate::field_map::reflection::FieldMapLayoutError;
use crate::field_map::{
    DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_REFERENCE_RID,
    FieldBlobEntry, FieldMapResource, ReferenceFieldRole, SerializedTypeOwnerKind, element_fixed_size,
};

use super::table_tail::ReferenceTableError;
use super::types::ReferenceLayoutId;
use super::utilities::utf16_ordinal_cmp;

pub(super) fn push_network_len(out: &mut Vec<u8>, len: usize) -> Result<(), ReferenceTableError> {
    let len = u32::try_from(len)
        .map_err(|_| ReferenceTableError::InvalidSchema("reference schema exceeds u32 length".to_owned()))?;
    out.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

pub(super) fn push_network_bytes(out: &mut Vec<u8>, value: &[u8]) -> Result<(), ReferenceTableError> {
    push_network_len(out, value.len())?;
    out.extend_from_slice(value);
    Ok(())
}

pub(super) fn push_network_string(out: &mut Vec<u8>, value: &str) -> Result<(), ReferenceTableError> {
    push_network_bytes(out, value.as_bytes())
}

pub(super) fn record_layout_signature(
    signatures: &mut HashMap<u64, Vec<u8>>,
    layout_id: ReferenceLayoutId,
    signature: Vec<u8>,
    full_name: &str,
) -> Result<(), FieldMapLayoutError> {
    if layout_id.value() == 0 {
        return Err(FieldMapLayoutError::ReservedZeroReferenceFingerprint {
            full_name: full_name.to_owned(),
        });
    }
    if let Some(previous) = signatures.get(&layout_id.value()) {
        if previous != &signature {
            return Err(FieldMapLayoutError::ReferenceFingerprintCollision {
                fingerprint: layout_id.value(),
            });
        }
    } else {
        signatures.insert(layout_id.value(), signature);
    }
    Ok(())
}

pub(crate) fn reference_layout_fingerprint(
    resource: &FieldMapResource,
    reference_type: &crate::field_map::ReferenceTypeEntry,
) -> Result<(ReferenceLayoutId, Vec<u8>), FieldMapLayoutError> {
    let owner_type_id = reference_type.field_blob.type_id;
    let blob = &reference_type.field_blob;
    let mut bytes = Vec::new();
    push_string(&mut bytes, "acacia-reference-layout");
    bytes.extend_from_slice(&blob.blob_size.to_le_bytes());
    bytes.extend_from_slice(&blob.blob_alignment.to_le_bytes());

    let mut fixed_fields = blob.fields.iter().collect::<Vec<_>>();
    fixed_fields.sort_by(|left, right| {
        (left.ecs_offset, left.name.as_str(), left.type_tag).cmp(&(
            right.ecs_offset,
            right.name.as_str(),
            right.type_tag,
        ))
    });
    push_len(&mut bytes, fixed_fields.len())?;
    for field in fixed_fields {
        push_string(&mut bytes, &field.name);
        bytes.push(field.type_tag);
        bytes.extend_from_slice(&field.ecs_offset.to_le_bytes());
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            push_contract_identity(
                &mut bytes,
                resource,
                owner_type_id,
                &field.name,
                ReferenceFieldRole::Fixed,
            )?;
        }
    }

    let mut dynamic_fields = blob.dynamic_fields.iter().collect::<Vec<_>>();
    dynamic_fields.sort_by(|left, right| left.name.cmp(&right.name));
    push_len(&mut bytes, dynamic_fields.len())?;
    for field in dynamic_fields {
        push_dynamic_layout(&mut bytes, resource, owner_type_id, field)?;
    }

    Ok((ReferenceLayoutId(xxhash_rust::xxh64::xxh64(&bytes, 0)), bytes))
}

pub(crate) fn script_packet_layout_fingerprint(blob: &FieldBlobEntry) -> Result<(u64, Vec<u8>), FieldMapLayoutError> {
    script_packet_layout_signature(blob)
}

pub(super) fn script_packet_layout_signature(blob: &FieldBlobEntry) -> Result<(u64, Vec<u8>), FieldMapLayoutError> {
    let mut bytes = Vec::new();
    push_string(&mut bytes, "acacia-script-packet-layout");
    bytes.push(0);
    bytes.extend_from_slice(&blob.blob_size.to_le_bytes());
    bytes.extend_from_slice(&blob.blob_alignment.to_le_bytes());

    let mut fixed_fields = blob.fields.iter().collect::<Vec<_>>();
    fixed_fields.sort_by(|left, right| {
        left.ecs_offset
            .cmp(&right.ecs_offset)
            .then_with(|| utf16_ordinal_cmp(&left.name, &right.name))
            .then_with(|| left.type_tag.cmp(&right.type_tag))
    });
    push_len(&mut bytes, fixed_fields.len())?;
    for field in fixed_fields {
        push_string(&mut bytes, &field.name);
        bytes.push(field.type_tag);
        bytes.extend_from_slice(&field.ecs_offset.to_le_bytes());
        let field_size =
            element_fixed_size(field.type_tag).ok_or_else(|| FieldMapLayoutError::UnsupportedFixedTag {
                type_id: blob.type_id,
                field: field.name.clone(),
                tag: field.type_tag,
            })?;
        bytes.extend_from_slice(
            &u32::try_from(field_size)
                .map_err(|_| FieldMapLayoutError::CountExceedsU32 {
                    what: "fixed field size",
                })?
                .to_le_bytes(),
        );
        if field.type_tag == FIELD_TAG_REFERENCE_RID {
            push_packet_role(&mut bytes, 0, None);
        }
    }

    let mut dynamic_fields = blob.dynamic_fields.iter().collect::<Vec<_>>();
    dynamic_fields.sort_by(|left, right| utf16_ordinal_cmp(&left.name, &right.name));
    push_len(&mut bytes, dynamic_fields.len())?;
    for field in dynamic_fields {
        push_packet_dynamic_layout(&mut bytes, field)?;
    }

    let layout_id = xxhash_rust::xxh64::xxh64(&bytes, 0);
    if layout_id == 0 {
        return Err(FieldMapLayoutError::ReservedZeroPacketLayoutId { type_id: blob.type_id });
    }
    Ok((layout_id, bytes))
}

fn push_dynamic_layout(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
) -> Result<(), FieldMapLayoutError> {
    push_string(out, &field.name);
    out.push(field.kind as u8);
    out.extend_from_slice(&[field.element_tag, field.key_tag, field.value_tag]);
    push_aggregate_layout(out, &field.element_layout)?;
    push_aggregate_layout(out, &field.key_layout)?;
    push_aggregate_layout(out, &field.value_layout)?;

    match field.kind {
        DynamicFieldKind::Scalar => push_role_contracts(
            out,
            resource,
            owner_type_id,
            field,
            DynamicReferenceRole::Value,
            field.value_tag,
            &field.value_layout,
        ),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => push_role_contracts(
            out,
            resource,
            owner_type_id,
            field,
            DynamicReferenceRole::Element,
            field.element_tag,
            &field.element_layout,
        ),
        DynamicFieldKind::Dictionary => {
            if field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field.key_layout.iter().any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID))
            {
                return Err(FieldMapLayoutError::ReferenceRidDictionaryKey {
                    owner_type_id,
                    field: field.name.clone(),
                });
            }
            push_role_contracts(
                out,
                resource,
                owner_type_id,
                field,
                DynamicReferenceRole::Value,
                field.value_tag,
                &field.value_layout,
            )
        }
    }
}

fn push_aggregate_layout(
    out: &mut Vec<u8>,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), FieldMapLayoutError> {
    push_len(out, layout.len())?;
    for leaf in layout {
        push_string(out, &leaf.path);
        out.push(leaf.tag);
    }
    Ok(())
}

fn push_role_contracts(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    tag: u8,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), FieldMapLayoutError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        push_contract_identity(
            out,
            resource,
            owner_type_id,
            &field.name,
            ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: None,
            },
        )?;
    } else if tag == DYNAMIC_TAG_AGGREGATE {
        for leaf in layout.iter().filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID) {
            push_contract_identity(
                out,
                resource,
                owner_type_id,
                &field.name,
                ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: Some(leaf.path.clone()),
                },
            )?;
        }
    }
    Ok(())
}

fn push_contract_identity(
    out: &mut Vec<u8>,
    resource: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: ReferenceFieldRole,
) -> Result<(), FieldMapLayoutError> {
    let binding = resource
        .reference_bindings()
        .iter()
        .find(|binding| {
            binding.owner_kind == SerializedTypeOwnerKind::Reference
                && binding.owner_type_id == owner_type_id
                && binding.field_name == field_name
                && binding.role == role
        })
        .ok_or_else(|| FieldMapLayoutError::MissingReferenceBinding {
            owner_type_id,
            field: field_name.to_owned(),
        })?;
    let contract = resource.reference_contract_by_id(binding.contract_id).ok_or_else(|| {
        FieldMapLayoutError::AbsentReferenceContract {
            owner_type_id,
            field: field_name.to_owned(),
            contract_id: binding.contract_id.0,
        }
    })?;
    push_string(out, &contract.declared_type);
    Ok(())
}

fn push_packet_dynamic_layout(out: &mut Vec<u8>, field: &DynamicFieldEntry) -> Result<(), FieldMapLayoutError> {
    push_string(out, &field.name);
    out.push(field.kind as u8);
    out.extend_from_slice(&[field.element_tag, field.key_tag, field.value_tag]);
    push_packet_aggregate_layout(out, &field.element_layout)?;
    push_packet_aggregate_layout(out, &field.key_layout)?;
    push_packet_aggregate_layout(out, &field.value_layout)?;

    match field.kind {
        DynamicFieldKind::Scalar => push_packet_role_layout(out, 2, field.value_tag, &field.value_layout),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            push_packet_role_layout(out, 1, field.element_tag, &field.element_layout)
        }
        DynamicFieldKind::Dictionary => {
            if field.key_tag == FIELD_TAG_REFERENCE_RID
                || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                    && field.key_layout.iter().any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID))
            {
                return Err(FieldMapLayoutError::ScriptRidDictionaryKey {
                    field: field.name.clone(),
                });
            }
            push_packet_role_layout(out, 2, field.value_tag, &field.value_layout)
        }
    }
}

fn push_packet_aggregate_layout(
    out: &mut Vec<u8>,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), FieldMapLayoutError> {
    let mut leaves = layout.iter().collect::<Vec<_>>();
    leaves.sort_by(|left, right| utf16_ordinal_cmp(&left.path, &right.path).then_with(|| left.tag.cmp(&right.tag)));
    push_len(out, leaves.len())?;
    for leaf in leaves {
        push_string(out, &leaf.path);
        out.push(leaf.tag);
    }
    Ok(())
}

fn push_packet_role_layout(
    out: &mut Vec<u8>,
    role: u8,
    tag: u8,
    layout: &[crate::field_map::AggregateLeaf],
) -> Result<(), FieldMapLayoutError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        push_packet_role(out, role, None);
    } else if tag == DYNAMIC_TAG_AGGREGATE {
        let mut leaves = layout
            .iter()
            .filter(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)
            .collect::<Vec<_>>();
        leaves.sort_by(|left, right| utf16_ordinal_cmp(&left.path, &right.path));
        for leaf in leaves {
            push_packet_role(out, role, Some(&leaf.path));
        }
    }
    Ok(())
}

fn push_packet_role(out: &mut Vec<u8>, role: u8, aggregate_path: Option<&str>) {
    out.push(role);
    push_string(out, aggregate_path.unwrap_or(""));
}

fn push_len(out: &mut Vec<u8>, len: usize) -> Result<(), FieldMapLayoutError> {
    let len = u32::try_from(len).map_err(|_| FieldMapLayoutError::CountExceedsU32 {
        what: "reference layout length",
    })?;
    out.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

fn push_string(out: &mut Vec<u8>, value: &str) {
    let len = u32::try_from(value.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}
