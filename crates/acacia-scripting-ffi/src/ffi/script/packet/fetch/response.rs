use std::collections::HashSet;

use acacia_ecs::World;
use acacia_script_fields::ScriptReferenceTable;
use acacia_script_fields::field_map::{DynamicFieldKind, FieldMapResource, SerializedTypeOwnerKind};
use acacia_script_fields::reference_table::types::{ReferenceEdgeSlot, ReferenceEdgeStorage, ReferencePayload};
use acacia_scripting_core::script_packet::wire::{
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL, DynamicEncoding, DynamicFieldRecord,
    FETCH_FLAG_ALL_DYNAMIC_FIELDS, FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY, FetchQuery, OwnerKey, OwnerKind,
    OwnerSnapshot, PacketStatus, PacketView, RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT,
    RESOLVED_REFERENCE_FLAG_NAME_PRESENT, RESOLVED_REFERENCE_FLAG_NULL, ReferenceRole, ResolvedReferenceRecord,
};

use super::super::decode::{PacketFailure, PacketResult, ResponseEncoder};
use super::super::owner::entity_from_bits;

use super::{OwnerData, ResolvedValue};

pub(super) fn resolve_references(
    world: &World,
    owner: OwnerKey,
    field_ids: &acacia_script_fields::field_map::field_ids::DeterministicFieldIds,
    payload: &ReferencePayload,
    requested_ids: &[u32],
    flags: u16,
) -> PacketResult<Vec<ResolvedValue>> {
    let entity = entity_from_bits(owner.entity_bits);
    let table = world.get_component::<ScriptReferenceTable>(entity);
    let schema = world.resource::<FieldMapResource>().reference_schema();
    let owner_kind = match owner.owner_kind {
        OwnerKind::Script => SerializedTypeOwnerKind::Script,
        OwnerKind::Reference => SerializedTypeOwnerKind::Reference,
    };
    let roles = schema
        .owner_payload_reference_roles(owner_kind, owner.concrete_type_id, payload)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    let requested = requested_ids.iter().copied().collect::<HashSet<_>>();
    let include_fixed = flags & FETCH_FLAG_FIXED_BLOB != 0;
    let include_all_dynamic = flags & FETCH_FLAG_ALL_DYNAMIC_FIELDS != 0;
    let mut resolved = Vec::new();
    for role in roles {
        let (field_name, reference_role) = match role.slot() {
            ReferenceEdgeSlot::Fixed { field, .. } => {
                if !include_fixed {
                    continue;
                }
                (field.as_str(), ReferenceRole::Fixed)
            }
            ReferenceEdgeSlot::Dynamic { field, .. } => {
                let field_id = field_ids
                    .id_for_name(field)
                    .ok_or_else(|| PacketFailure::new(PacketStatus::Internal, "reference role has no field ID"))?;
                if !include_all_dynamic && !requested.contains(&field_id) {
                    continue;
                }
                let role = match role.storage() {
                    ReferenceEdgeStorage::Array | ReferenceEdgeStorage::List | ReferenceEdgeStorage::Set => {
                        ReferenceRole::DynamicElement
                    }
                    ReferenceEdgeStorage::Direct | ReferenceEdgeStorage::DictionaryValue => ReferenceRole::DynamicValue,
                };
                (field.as_str(), role)
            }
        };
        let field_id = field_ids.id_for_name(field_name).ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "reference role has no deterministic field ID")
        })?;
        let wire_offset = u32::try_from(role.byte_offset())
            .map_err(|_| PacketFailure::new(PacketStatus::LimitExceeded, "reference byte offset exceeds u32"))?;
        if role.target().is_null() {
            resolved.push(ResolvedValue {
                record: ResolvedReferenceRecord {
                    occurrence_id: 1,
                    field_id,
                    wire_offset,
                    role: reference_role,
                    flags: RESOLVED_REFERENCE_FLAG_NULL,
                    reference_id: 0,
                    table_owner_id: 0,
                    concrete_type_id: 0,
                    layout_id: 0,
                    gc_handle: 0,
                    canonical_name_offset: 0,
                    canonical_name_length: 0,
                },
                canonical_name: None,
            });
            continue;
        }
        let table = table
            .as_deref()
            .ok_or_else(|| PacketFailure::new(PacketStatus::IdentityMismatch, "nonnull RID has no reference table"))?;
        let target = table
            .get(role.target())
            .ok_or_else(|| PacketFailure::new(PacketStatus::IdentityMismatch, "RID target is absent"))?;
        let name = table
            .canonical_reference_type_name(target.concrete_type_id())
            .ok_or_else(|| PacketFailure::new(PacketStatus::Internal, "target type name is absent"))?
            .to_owned();
        let mut target_flags = RESOLVED_REFERENCE_FLAG_NAME_PRESENT;
        if target.gc_handle().0 != 0 {
            target_flags |= RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT;
        }
        resolved.push(ResolvedValue {
            record: ResolvedReferenceRecord {
                occurrence_id: 1,
                field_id,
                wire_offset,
                role: reference_role,
                flags: target_flags,
                reference_id: role.target().value(),
                table_owner_id: table.owner().value(),
                concrete_type_id: target.concrete_type_id(),
                layout_id: target.layout_id().value(),
                gc_handle: target.gc_handle().0,
                canonical_name_offset: 0,
                canonical_name_length: 0,
            },
            canonical_name: Some(name),
        });
    }
    resolved.sort_by_key(|value| {
        (
            value.record.field_id,
            u16::from(value.record.role),
            value.record.wire_offset,
        )
    });
    for (index, value) in resolved.iter_mut().enumerate() {
        value.record.occurrence_id = u32::try_from(index + 1)
            .map_err(|_| PacketFailure::new(PacketStatus::LimitExceeded, "reference occurrence overflow"))?;
    }
    Ok(resolved)
}

pub(super) fn encode_response(
    view: &PacketView<'_>,
    query: FetchQuery,
    data: &mut OwnerData,
    storage_epoch: u64,
) -> PacketResult<Vec<u8>> {
    let metadata_only = query.flags & FETCH_FLAG_METADATA_ONLY != 0;
    let mut response = ResponseEncoder::new::<OwnerSnapshot>(view.header(), 0, storage_epoch, 1)?;
    let (dynamic_offset, dynamic_count) = response.reserve_records::<DynamicFieldRecord>(data.dynamic.len())?;
    let (resolved_offset, resolved_count) = response.reserve_records::<ResolvedReferenceRecord>(data.resolved.len())?;
    let (fixed_offset, fixed_length) = if metadata_only {
        (0, 0)
    } else {
        response.append_bytes(&data.fixed)?
    };

    for (index, value) in data.dynamic.iter().enumerate() {
        let (data_offset, data_length) = if metadata_only {
            (0, 0)
        } else {
            response.append_bytes(&value.bytes)?
        };
        let mut flags = 0;
        if is_null_payload(&value.bytes) {
            flags |= DYNAMIC_FIELD_FLAG_IS_NULL;
        }
        if value.metadata.contains_reference_rid() {
            flags |= DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES;
        }
        response.set_reserved_record(
            dynamic_offset,
            index,
            &DynamicFieldRecord {
                field_id: value.field_id,
                encoding: dynamic_encoding(value.metadata.kind),
                flags,
                field_revision: value.revision,
                data_offset,
                data_length,
            },
        )?;
    }
    for (index, value) in data.resolved.iter_mut().enumerate() {
        if let Some(name) = &value.canonical_name {
            let (offset, length) = response.append_bytes(name.as_bytes())?;
            value.record.canonical_name_offset = offset;
            value.record.canonical_name_length = length;
        }
        response.set_reserved_record(resolved_offset, index, &value.record)?;
    }
    let (canonical_name_offset, canonical_name_length) = response.append_bytes(data.canonical_name.as_bytes())?;
    response.set_top_record(
        0,
        &OwnerSnapshot {
            owner: data.owner,
            owner_revision: data.owner_revision,
            fixed_revision: data.fixed_revision,
            graph_revision: data.graph_revision,
            fixed_offset,
            fixed_length,
            dynamic_records_offset: dynamic_offset,
            dynamic_record_count: dynamic_count,
            resolved_references_offset: resolved_offset,
            resolved_reference_count: resolved_count,
            canonical_name_offset,
            canonical_name_length,
        },
    )?;
    response.finish()
}

fn dynamic_encoding(kind: DynamicFieldKind) -> DynamicEncoding {
    match kind {
        DynamicFieldKind::Scalar => DynamicEncoding::Scalar,
        DynamicFieldKind::Array => DynamicEncoding::Array,
        DynamicFieldKind::List => DynamicEncoding::List,
        DynamicFieldKind::Dictionary => DynamicEncoding::Dictionary,
        DynamicFieldKind::Set => DynamicEncoding::Set,
    }
}

fn is_null_payload(bytes: &[u8]) -> bool {
    bytes.get(..4) == Some((-1i32).to_le_bytes().as_slice())
}
