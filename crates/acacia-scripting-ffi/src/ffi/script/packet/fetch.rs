use std::collections::{BTreeMap, HashSet};

use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry, FieldMapResource, SerializedTypeOwnerKind,
};
use acacia_scripting_core::reference_table::{
    ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferencePayload,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::revision::{FieldStorage, ScriptStorageEpoch};
use acacia_scripting_core::script_packet::wire::{
    read_u32, DynamicEncoding, DynamicFieldRecord, FetchQuery, OwnerKey, OwnerKind, OwnerSnapshot,
    PacketStatus, PacketView, ReferenceRole, ResolvedReferenceRecord, WireRange,
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL,
    FETCH_FLAG_ALL_DYNAMIC_FIELDS, FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY,
    FETCH_FLAG_RESOLVE_REFERENCES, PACKET_FLAG_UNCHANGED, RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT,
    RESOLVED_REFERENCE_FLAG_NAME_PRESENT, RESOLVED_REFERENCE_FLAG_NULL,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptStore, ScriptReferenceTable};

use super::decode::{validate_top_level, PacketFailure, PacketResult, ResponseEncoder};
use super::owner::{
    entity_from_bits, validate_script_attachment, ScriptOwnerIdentity, ScriptPacketRevisionStore,
};

struct DynamicValue {
    field_id: u32,
    metadata: DynamicFieldEntry,
    revision: u64,
    bytes: Vec<u8>,
}

struct ResolvedValue {
    record: ResolvedReferenceRecord,
    canonical_name: Option<String>,
}

struct OwnerData {
    owner: OwnerKey,
    owner_revision: u64,
    fixed_revision: u64,
    graph_revision: u64,
    fixed: Vec<u8>,
    dynamic: Vec<DynamicValue>,
    resolved: Vec<ResolvedValue>,
    canonical_name: String,
}

pub(super) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    let queries = validate_top_level::<FetchQuery>(view)?;
    if queries.len() != 1 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "FETCH requires exactly one owner query",
        ));
    }
    let query = queries[0];
    let field_ids = decode_field_ids(view, query)?;
    validate_selection(query, &field_ids)?;
    validate_script_attachment(world, query.owner)?;

    let mut data = match query.owner.owner_kind {
        OwnerKind::Script => collect_script(world, query, &field_ids)?,
        OwnerKind::Reference => collect_reference(world, query, &field_ids)?,
    };

    let storage_epoch = world
        .get_resource::<ScriptStorageEpoch>()
        .ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "script storage epoch is absent")
        })?
        .get();
    if query.known_owner_revision == data.owner_revision
        && query.flags & FETCH_FLAG_RESOLVE_REFERENCES == 0
    {
        let mut response =
            ResponseEncoder::new::<OwnerSnapshot>(view.header(), 0, storage_epoch, 0)?;
        response.header_mut().flags |= PACKET_FLAG_UNCHANGED;
        return response.finish();
    }

    encode_response(view, query, &mut data, storage_epoch)
}

fn decode_field_ids(view: &PacketView<'_>, query: FetchQuery) -> PacketResult<Vec<u32>> {
    let expected_length = u32::from(query.field_count)
        .checked_mul(4)
        .ok_or_else(|| PacketFailure::new(PacketStatus::LimitExceeded, "field IDs overflow"))?;
    if view.header().payload_offset != query.field_ids_offset
        || view.header().payload_length != expected_length
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "FETCH field IDs do not exactly span the request payload",
        ));
    }
    let range = WireRange::bytes(query.field_ids_offset, expected_length, "FETCH field IDs")?;
    view.validate_canonical_subranges(
        WireRange::bytes(
            view.header().payload_offset,
            view.header().payload_length,
            "FETCH payload",
        )?,
        &[range],
    )?;
    let bytes = view.byte_range(query.field_ids_offset, expected_length, "FETCH field IDs")?;
    let mut result = Vec::with_capacity(usize::from(query.field_count));
    for chunk in bytes.chunks_exact(4) {
        result.push(read_u32(chunk, 0)?);
    }
    if result
        .windows(2)
        .any(|pair| pair[0] == 0 || pair[0] >= pair[1])
        || result.last() == Some(&0)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "FETCH field IDs must be nonzero, unique, and ascending",
        ));
    }
    Ok(result)
}

fn validate_selection(query: FetchQuery, field_ids: &[u32]) -> PacketResult<()> {
    if !field_ids.is_empty() && query.flags & FETCH_FLAG_ALL_DYNAMIC_FIELDS != 0 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "FETCH cannot combine selected fields with ALL_DYNAMIC_FIELDS",
        ));
    }
    Ok(())
}

fn collect_script(
    world: &mut World,
    query: FetchQuery,
    requested_ids: &[u32],
) -> PacketResult<OwnerData> {
    let entity = entity_from_bits(query.owner.entity_bits);
    if !world.is_alive(entity) {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script owner entity is dead",
        ));
    }

    let (blob, field_ids, expected_layout) = {
        let fields = world.get_resource::<FieldMapResource>().ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "field-map resource is absent")
        })?;
        let blob = fields
            .get_by_id(query.owner.concrete_type_id)
            .cloned()
            .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "script type is unknown"))?;
        let field_ids = fields
            .script_packet_field_ids(query.owner.concrete_type_id)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
            .clone();
        let layout = fields
            .script_packet_layout_id(query.owner.concrete_type_id)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?;
        (blob, field_ids, layout)
    };
    if query.owner.layout_id != expected_layout {
        return Err(PacketFailure::new(
            PacketStatus::IdentityMismatch,
            "script owner packet layout does not match canonical metadata",
        ));
    }

    let (blob_bytes, canonical_name) = {
        let types = world.get_resource::<ScriptTypeMap>().ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "script type map is absent")
        })?;
        let info = types
            .get(ScriptTypeId(query.owner.concrete_type_id))
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "script type is not registered")
            })?;
        (info.field_blob_size, info.name.clone())
    };
    let script_type_id = ScriptTypeId(query.owner.concrete_type_id);
    let attached = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
        .is_some_and(|entry| entry.slot().gc_handle != 0);
    if !attached {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script is not attached to its owner entity",
        ));
    }
    if blob_bytes != blob.blob_size as usize {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "registered script blob size disagrees with field metadata",
        ));
    }

    let fixed = copy_fixed(world, entity, script_type_id, blob_bytes)?;
    let selected = selected_dynamic_fields(&blob, &field_ids, requested_ids, query.flags)?;
    let dynamic_component = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.dynamic_fields(entity));
    let mut dynamic = Vec::with_capacity(selected.len());
    let mut observed_versions = Vec::with_capacity(blob.dynamic_fields.len());
    for metadata in &blob.dynamic_fields {
        let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::Internal,
                "dynamic metadata has no deterministic field ID",
            )
        })?;
        let source_version = dynamic_component
            .and_then(|fields| fields.get(blob.type_id, &metadata.name))
            .map_or(0, |value| value.version);
        observed_versions.push((field_id, source_version));
    }
    for (field_id, metadata) in selected {
        let value = dynamic_component.and_then(|fields| fields.get(blob.type_id, &metadata.name));
        let bytes = match value {
            Some(value) => value.bytes.clone(),
            None => {
                let default = blob
                    .dynamic_defaults
                    .iter()
                    .find(|default| default.name == metadata.name)
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            format!(
                                "dynamic field {:?} has no authoritative value",
                                metadata.name
                            ),
                        )
                    })?;
                default.bytes.clone()
            }
        };
        dynamic.push(DynamicValue {
            field_id,
            metadata: metadata.clone(),
            revision: 0,
            bytes,
        });
    }

    let identity = ScriptOwnerIdentity {
        entity_bits: query.owner.entity_bits,
        type_id: blob.type_id,
    };
    let observed = world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(identity, Some(fixed.as_slice()), &observed_versions)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    for value in &mut dynamic {
        value.revision = world
            .resource::<ScriptPacketRevisionStore>()
            .field_revision(identity, value.field_id)
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "dynamic revision was not initialized",
                )
            })?;
    }
    if observed.changed {
        world
            .resource_mut::<ScriptStorageEpoch>()
            .advance()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }

    let graph_revision = world
        .get_component::<ScriptReferenceTable>(entity)
        .map_or(1, ScriptReferenceTable::graph_revision);
    let resolved = if query.flags & FETCH_FLAG_RESOLVE_REFERENCES != 0 {
        let payload = script_payload(world, entity, &blob, fixed.clone())?;
        resolve_references(
            world,
            query.owner,
            &field_ids,
            &payload,
            requested_ids,
            query.flags,
        )?
    } else {
        Vec::new()
    };

    Ok(OwnerData {
        owner: query.owner,
        owner_revision: observed.owner_revision,
        fixed_revision: observed.fixed_revision,
        graph_revision,
        fixed: if query.flags & FETCH_FLAG_FIXED_BLOB != 0 {
            fixed
        } else {
            Vec::new()
        },
        dynamic,
        resolved,
        canonical_name,
    })
}

fn collect_reference(
    world: &mut World,
    query: FetchQuery,
    requested_ids: &[u32],
) -> PacketResult<OwnerData> {
    let entity = entity_from_bits(query.owner.entity_bits);
    let (entry, graph_revision, canonical_name, field_ids, blob) = {
        let table = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "reference table is absent")
            })?;
        if table.owner().get() != query.owner.table_owner_id {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table owner identity changed",
            ));
        }
        let reference_id = ReferenceId::new(query.owner.reference_id).map_err(|error| {
            PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string())
        })?;
        let entry = table.get(reference_id).cloned().ok_or_else(|| {
            PacketFailure::new(PacketStatus::NotFound, "reference owner is absent")
        })?;
        if entry.concrete_type_id() != query.owner.concrete_type_id
            || entry.layout_id().get() != query.owner.layout_id
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference owner type or layout identity changed",
            ));
        }
        let canonical_name = table
            .canonical_reference_type_name(entry.concrete_type_id())
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "reference type name is absent")
            })?
            .to_owned();
        let fields = world.resource::<FieldMapResource>();
        let field_ids = fields
            .reference_packet_field_ids(entry.concrete_type_id())
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
            .clone();
        let blob = fields
            .reference_type_by_id(entry.concrete_type_id())
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "reference metadata is absent")
            })?
            .field_blob
            .clone();
        (
            entry,
            table.graph_revision(),
            canonical_name,
            field_ids,
            blob,
        )
    };

    let selected = selected_dynamic_fields(&blob, &field_ids, requested_ids, query.flags)?;
    let mut dynamic = Vec::with_capacity(selected.len());
    for (field_id, metadata) in selected {
        let bytes = entry
            .dynamic()
            .get(&metadata.name)
            .cloned()
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    format!("reference dynamic field {:?} is absent", metadata.name),
                )
            })?;
        let revision = entry.dynamic_revision(&metadata.name).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::Internal,
                "reference dynamic revision is absent",
            )
        })?;
        dynamic.push(DynamicValue {
            field_id,
            metadata: metadata.clone(),
            revision,
            bytes,
        });
    }
    let resolved = if query.flags & FETCH_FLAG_RESOLVE_REFERENCES != 0 {
        resolve_references(
            world,
            query.owner,
            &field_ids,
            entry.payload(),
            requested_ids,
            query.flags,
        )?
    } else {
        Vec::new()
    };

    Ok(OwnerData {
        owner: query.owner,
        owner_revision: entry.owner_revision(),
        fixed_revision: entry.fixed_revision(),
        graph_revision,
        fixed: if query.flags & FETCH_FLAG_FIXED_BLOB != 0 {
            entry.fixed().to_vec()
        } else {
            Vec::new()
        },
        dynamic,
        resolved,
        canonical_name,
    })
}

fn selected_dynamic_fields<'a>(
    blob: &'a FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    requested_ids: &[u32],
    flags: u16,
) -> PacketResult<Vec<(u32, &'a DynamicFieldEntry)>> {
    let requested = requested_ids.iter().copied().collect::<HashSet<_>>();
    let all = flags & FETCH_FLAG_ALL_DYNAMIC_FIELDS != 0;
    let mut result = Vec::new();
    for assignment in field_ids.assignments() {
        if assignment.storage != FieldStorage::Dynamic {
            if requested.contains(&assignment.id) {
                return Err(PacketFailure::new(
                    PacketStatus::InvalidPacket,
                    "FETCH field selection contains a fixed field ID",
                ));
            }
            continue;
        }
        if !all && !requested.contains(&assignment.id) {
            continue;
        }
        let metadata = blob
            .dynamic_fields
            .iter()
            .find(|field| field.name == assignment.canonical_name)
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "packet field metadata is inconsistent",
                )
            })?;
        result.push((assignment.id, metadata));
    }
    if !all && result.len() != requested.len() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "FETCH selects an unknown field ID",
        ));
    }
    Ok(result)
}

pub(super) fn copy_fixed(
    world: &World,
    entity: acacia_core::Entity,
    script_type_id: ScriptTypeId,
    length: usize,
) -> PacketResult<Vec<u8>> {
    let fields = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.get(entity, script_type_id))
        .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "script storage is absent"))?
        .fixed_fields();
    if fields.len() != length {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "script fixed storage length disagrees with metadata",
        ));
    }
    Ok(fields.to_vec())
}

pub(super) fn script_payload(
    world: &World,
    entity: acacia_core::Entity,
    blob: &FieldBlobEntry,
    fixed: Vec<u8>,
) -> PacketResult<ReferencePayload> {
    let fields = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.dynamic_fields(entity));
    let mut dynamic = BTreeMap::new();
    for metadata in &blob.dynamic_fields {
        let bytes = fields
            .and_then(|values| values.get(blob.type_id, &metadata.name))
            .map(|value| value.bytes.clone())
            .or_else(|| {
                blob.dynamic_defaults
                    .iter()
                    .find(|default| default.name == metadata.name)
                    .map(|default| default.bytes.clone())
            })
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic payload is incomplete",
                )
            })?;
        dynamic.insert(metadata.name.clone(), bytes);
    }
    Ok(ReferencePayload::new(fixed, dynamic))
}

fn resolve_references(
    world: &World,
    owner: OwnerKey,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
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
                let field_id = field_ids.id_for_name(field).ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "reference role has no field ID")
                })?;
                if !include_all_dynamic && !requested.contains(&field_id) {
                    continue;
                }
                let role = match role.storage() {
                    ReferenceEdgeStorage::Array
                    | ReferenceEdgeStorage::List
                    | ReferenceEdgeStorage::Set => ReferenceRole::DynamicElement,
                    ReferenceEdgeStorage::Direct | ReferenceEdgeStorage::DictionaryValue => {
                        ReferenceRole::DynamicValue
                    }
                };
                (field.as_str(), role)
            }
        };
        let field_id = field_ids.id_for_name(field_name).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::Internal,
                "reference role has no deterministic field ID",
            )
        })?;
        let wire_offset = u32::try_from(role.byte_offset()).map_err(|_| {
            PacketFailure::new(
                PacketStatus::LimitExceeded,
                "reference byte offset exceeds u32",
            )
        })?;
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
        let table = table.ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "nonnull RID has no reference table",
            )
        })?;
        let target = table.get(role.target()).ok_or_else(|| {
            PacketFailure::new(PacketStatus::IdentityMismatch, "RID target is absent")
        })?;
        let name = table
            .canonical_reference_type_name(target.concrete_type_id())
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "target type name is absent")
            })?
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
                reference_id: role.target().get(),
                table_owner_id: table.owner().get(),
                concrete_type_id: target.concrete_type_id(),
                layout_id: target.layout_id().get(),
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
        value.record.occurrence_id = u32::try_from(index + 1).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "reference occurrence overflow")
        })?;
    }
    Ok(resolved)
}

fn encode_response(
    view: &PacketView<'_>,
    query: FetchQuery,
    data: &mut OwnerData,
    storage_epoch: u64,
) -> PacketResult<Vec<u8>> {
    let metadata_only = query.flags & FETCH_FLAG_METADATA_ONLY != 0;
    let mut response = ResponseEncoder::new::<OwnerSnapshot>(view.header(), 0, storage_epoch, 1)?;
    let (dynamic_offset, dynamic_count) =
        response.reserve_records::<DynamicFieldRecord>(data.dynamic.len())?;
    let (resolved_offset, resolved_count) =
        response.reserve_records::<ResolvedReferenceRecord>(data.resolved.len())?;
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
    let (canonical_name_offset, canonical_name_length) =
        response.append_bytes(data.canonical_name.as_bytes())?;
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
