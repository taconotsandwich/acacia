use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    element_fixed_size, FieldBlobEntry, FieldMapResource, FIELD_TAG_REFERENCE_RID,
};
use acacia_scripting_core::reference_table::{
    DetachedReferenceNode, ReferenceId, ReferenceMutationPatch, ReferenceMutationSource,
    ReferenceOwnerId, ReferencePayload, ReferenceRoot,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::limits::ensure_owner_payload_bytes;
use acacia_scripting_core::script_packet::revision::{FieldStorage, ScriptStorageEpoch};
use acacia_scripting_core::script_packet::transaction::PreparedReferenceTransaction;
use acacia_scripting_core::script_packet::wire::{
    AdoptionField, AdoptionNode, MutationPatch, OwnerKind, PacketStatus, PacketView,
    PrepareReceipt, PrepareSourceRecord, WireRange, WireRecord, PATCH_FLAG_DETACHED_REFERENCE_IDS,
    PREPARE_RECEIPT_FLAG_CREATED_TABLE, PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS,
    PREPARE_RECEIPT_FLAG_NO_TABLE,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{
    DynamicFieldValue, DynamicScriptFields, ManagedScriptStore, PendingScriptFields,
    ScriptReferenceTable,
};

use super::decode::{validate_top_level, PacketFailure, PacketResult, ResponseEncoder};
use super::fetch::{copy_fixed, script_payload};
use super::owner::{
    entity_from_bits, validate_script_attachment, ScriptOwnerIdentity, ScriptPacketRevisionStore,
};
use super::transaction::{
    digest_to_wire, require_active_serial, staged_bytes, PreparedEntry, PreparedSource,
    PreparedTransactionRegistry, TransactionLock,
};

const _: () = assert!(PrepareReceipt::SIZE <= PrepareSourceRecord::SIZE);

struct DecodedPatch {
    wire: MutationPatch,
    replacement: Vec<u8>,
}

struct DecodedNode {
    wire: AdoptionNode,
    fixed: Vec<u8>,
    fields: Vec<DecodedNodeField>,
}

struct DecodedNodeField {
    wire: AdoptionField,
    data: Vec<u8>,
}

pub(super) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    let active_serial = require_active_serial(world)?;
    let records = validate_top_level::<PrepareSourceRecord>(view)?;
    if records.len() != 1 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE requires exactly one source record",
        ));
    }
    let request = records[0];
    if request.patch_count == 0 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE requires at least one mutation patch",
        ));
    }
    let (patches, nodes) = decode_body(view, request)?;
    validate_script_attachment(world, request.owner)?;
    let entry = match request.owner.owner_kind {
        OwnerKind::Script => prepare_script(world, request, &patches, &nodes, active_serial)?,
        OwnerKind::Reference => prepare_reference(world, request, &patches, &nodes, active_serial)?,
    };
    let digest = entry.transaction.digest();
    let adoption_count = entry.transaction.adoptions().len();
    let retirement_count = entry.transaction.retirements().len();
    let fetch_required = 64usize
        .checked_add(32)
        .and_then(|bytes| {
            adoption_count
                .checked_mul(40)
                .and_then(|tail| bytes.checked_add(tail))
        })
        .and_then(|bytes| {
            retirement_count
                .checked_mul(48)
                .and_then(|tail| bytes.checked_add(tail))
        })
        .ok_or_else(|| {
            PacketFailure::new(PacketStatus::LimitExceeded, "prepared-plan size overflow")
        })?;
    acacia_scripting_core::script_packet::limits::ensure_packet_bytes(fetch_required)
        .map_err(|error| PacketFailure::new(PacketStatus::LimitExceeded, error.to_string()))?;
    let mut flags = 0;
    if entry.created_table {
        flags |= PREPARE_RECEIPT_FLAG_CREATED_TABLE;
    }
    if entry.no_table {
        flags |= PREPARE_RECEIPT_FLAG_NO_TABLE;
    }
    if retirement_count != 0 {
        flags |= PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS;
    }
    let receipt = PrepareReceipt {
        plan_digest: digest_to_wire(digest),
        fetch_prepared_required_bytes: u32::try_from(fetch_required).map_err(|_| {
            PacketFailure::new(
                PacketStatus::LimitExceeded,
                "prepared-plan size exceeds u32",
            )
        })?,
        adoption_count: u32::try_from(adoption_count).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "adoption count exceeds u32")
        })?,
        retirement_count: u32::try_from(retirement_count).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "retirement count exceeds u32")
        })?,
        flags,
        expiry_dispatch_serial: active_serial,
        predicted_owner_revision: entry.predicted_owner_revision,
    };
    let transaction_id = world
        .resource_mut::<PreparedTransactionRegistry>()
        .insert(entry)?;
    let storage_epoch = world.resource::<ScriptStorageEpoch>().get();
    let encoded = (|| {
        let mut response = ResponseEncoder::new::<PrepareReceipt>(
            view.header(),
            transaction_id,
            storage_epoch,
            1,
        )?;
        response.set_top_record(0, &receipt)?;
        response.finish()
    })();
    if encoded.is_err() {
        let _ = world
            .resource_mut::<PreparedTransactionRegistry>()
            .remove(transaction_id);
    }
    encoded
}

fn decode_body(
    view: &PacketView<'_>,
    source: PrepareSourceRecord,
) -> PacketResult<(Vec<DecodedPatch>, Vec<DecodedNode>)> {
    let patch_records = view.records::<MutationPatch>(
        source.patches_offset,
        source.patch_count,
        "PREPARE patches",
    )?;
    if patch_records
        .windows(2)
        .any(|pair| pair[0].field_id >= pair[1].field_id)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE patch field IDs must be unique and ascending",
        ));
    }
    if patch_records
        .iter()
        .any(|patch| patch.flags != PATCH_FLAG_DETACHED_REFERENCE_IDS)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE patches require detached-reference encoding",
        ));
    }
    let node_records = view.records::<AdoptionNode>(
        source.nodes_offset,
        source.node_count,
        "PREPARE adoption nodes",
    )?;
    let field_records = view.records::<AdoptionField>(
        source.node_fields_offset,
        source.node_field_count,
        "PREPARE adoption fields",
    )?;

    let mut ranges = vec![
        WireRange::records::<MutationPatch>(
            source.patches_offset,
            source.patch_count,
            "PREPARE patches",
        )?,
        WireRange::records::<AdoptionNode>(
            source.nodes_offset,
            source.node_count,
            "PREPARE adoption nodes",
        )?,
        WireRange::records::<AdoptionField>(
            source.node_fields_offset,
            source.node_field_count,
            "PREPARE adoption fields",
        )?,
    ];
    for patch in &patch_records {
        ranges.push(WireRange::bytes(
            patch.replacement_offset,
            patch.replacement_length,
            "PREPARE patch replacement",
        )?);
    }
    let mut field_cursor = 0usize;
    for (node_index, node) in node_records.iter().enumerate() {
        if node.local_reference_id != u32::try_from(node_index + 1).unwrap_or(u32::MAX)
            || node.dynamic_start as usize != field_cursor
        {
            return Err(PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption nodes must use dense local IDs and field ranges",
            ));
        }
        let field_end = field_cursor
            .checked_add(node.dynamic_count as usize)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::LimitExceeded, "adoption field range overflow")
            })?;
        let fields = field_records.get(field_cursor..field_end).ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption field range exceeds its flattened fields",
            )
        })?;
        if fields
            .iter()
            .any(|field| field.local_reference_id != node.local_reference_id || field.flags != 0)
            || fields
                .windows(2)
                .any(|pair| pair[0].field_id >= pair[1].field_id)
        {
            return Err(PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE adoption fields are not canonical for their node",
            ));
        }
        field_cursor = field_end;
    }
    if field_cursor != field_records.len() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE adoption fields are not owned by exactly one node",
        ));
    }
    for node in &node_records {
        ranges.push(WireRange::bytes(
            node.fixed_offset,
            node.fixed_length,
            "PREPARE adoption fixed bytes",
        )?);
        let start = node.dynamic_start as usize;
        let end = start + node.dynamic_count as usize;
        for field in &field_records[start..end] {
            ranges.push(WireRange::bytes(
                field.data_offset,
                field.data_length,
                "PREPARE adoption field bytes",
            )?);
        }
    }
    if ranges
        .iter()
        .filter(|range| range.length() != 0)
        .map(|range| range.offset())
        .collect::<Vec<_>>()
        .windows(2)
        .any(|pair| pair[0] >= pair[1])
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "PREPARE nested ranges are not in canonical wire order",
        ));
    }
    view.validate_canonical_subranges(
        WireRange::bytes(
            view.header().payload_offset,
            view.header().payload_length,
            "PREPARE payload",
        )?,
        &ranges,
    )?;

    let patches = patch_records
        .into_iter()
        .map(|wire| {
            Ok(DecodedPatch {
                replacement: view
                    .byte_range(
                        wire.replacement_offset,
                        wire.replacement_length,
                        "PREPARE patch replacement",
                    )?
                    .to_vec(),
                wire,
            })
        })
        .collect::<PacketResult<Vec<_>>>()?;
    let mut nodes = Vec::with_capacity(node_records.len());
    for wire in node_records {
        let start = wire.dynamic_start as usize;
        let end = start + wire.dynamic_count as usize;
        let fields = field_records[start..end]
            .iter()
            .copied()
            .map(|field| {
                Ok(DecodedNodeField {
                    data: view
                        .byte_range(
                            field.data_offset,
                            field.data_length,
                            "PREPARE adoption field bytes",
                        )?
                        .to_vec(),
                    wire: field,
                })
            })
            .collect::<PacketResult<Vec<_>>>()?;
        nodes.push(DecodedNode {
            fixed: view
                .byte_range(
                    wire.fixed_offset,
                    wire.fixed_length,
                    "PREPARE adoption fixed bytes",
                )?
                .to_vec(),
            fields,
            wire,
        });
    }
    let staged_owner_bytes = patches
        .iter()
        .map(|patch| patch.replacement.len())
        .chain(nodes.iter().flat_map(|node| {
            std::iter::once(node.fixed.len())
                .chain(node.fields.iter().map(|field| field.data.len()))
        }))
        .try_fold(0usize, |total, bytes| total.checked_add(bytes))
        .ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::LimitExceeded,
                "PREPARE owner byte total overflow",
            )
        })?;
    ensure_owner_payload_bytes(staged_owner_bytes)
        .map_err(|error| PacketFailure::new(PacketStatus::LimitExceeded, error.to_string()))?;
    Ok((patches, nodes))
}

fn prepare_script(
    world: &mut World,
    request: PrepareSourceRecord,
    decoded_patches: &[DecodedPatch],
    decoded_nodes: &[DecodedNode],
    active_serial: u64,
) -> PacketResult<PreparedEntry> {
    let entity = entity_from_bits(request.owner.entity_bits);
    if !world.is_alive(entity) {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script source entity is dead",
        ));
    }
    let (blob, field_ids, expected_layout) = {
        let fields = world.resource::<FieldMapResource>();
        (
            fields
                .get_by_id(request.owner.concrete_type_id)
                .cloned()
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::NotFound, "script source type is unknown")
                })?,
            fields
                .script_packet_field_ids(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
                .clone(),
            fields
                .script_packet_layout_id(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?,
        )
    };
    if request.owner.layout_id != expected_layout {
        return Err(PacketFailure::new(
            PacketStatus::IdentityMismatch,
            "script source packet layout changed before PREPARE",
        ));
    }
    let fixed_length = {
        let types = world.resource::<ScriptTypeMap>();
        let info = types
            .get(ScriptTypeId(request.owner.concrete_type_id))
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "script source is not registered")
            })?;
        info.field_blob_size
    };
    let script_type_id = ScriptTypeId(request.owner.concrete_type_id);
    let attachment = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| {
            let entry = store.get(entity, script_type_id)?;
            (entry.slot().gc_handle != 0 && entry.attachment_identity() != 0)
                .then_some((entry.attachment_identity(), store.topology_revision()))
        });
    let Some((attachment_identity, topology_revision)) = attachment else {
        return Err(PacketFailure::new(
            PacketStatus::NotFound,
            "script source is not attached",
        ));
    };
    if fixed_length != blob.blob_size as usize {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "script source blob registration disagrees with metadata",
        ));
    }
    let fixed = copy_fixed(world, entity, script_type_id, fixed_length)?;
    let previous_payload = script_payload(world, entity, &blob, fixed.clone())?;
    let identity = ScriptOwnerIdentity {
        entity_bits: request.owner.entity_bits,
        type_id: blob.type_id,
    };
    let observed_versions = script_dynamic_versions(world, entity, &blob, &field_ids)?;
    let observed = world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(identity, Some(&fixed), &observed_versions)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    if observed.changed {
        world
            .resource_mut::<ScriptStorageEpoch>()
            .advance()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    if observed.owner_revision != request.expected_owner_revision {
        return Err(revision_conflict(
            "script source owner revision changed before PREPARE",
        ));
    }
    let existing_table = world.get_component::<ScriptReferenceTable>(entity);
    let actual_graph_revision = existing_table.map_or(1, ScriptReferenceTable::graph_revision);
    if actual_graph_revision != request.expected_graph_revision {
        return Err(revision_conflict(
            "script reference graph changed before PREPARE",
        ));
    }
    if existing_table.is_none() && request.external_table_owner_id != 0 {
        return Err(PacketFailure::new(
            PacketStatus::IdentityMismatch,
            "a new script reference table cannot name an external table owner",
        ));
    }
    let patches = build_mutation_patches(
        world,
        request.owner.owner_kind,
        &blob,
        &field_ids,
        &previous_payload,
        identity,
        None,
        observed.fixed_revision,
        decoded_patches,
    )?;
    let mutation_field_ids = changed_field_ids(&patches, &field_ids)?;
    let nodes = build_nodes(world, decoded_nodes)?;
    let source = ReferenceMutationSource::script(blob.type_id);
    let external_owner = external_owner(request.external_table_owner_id)?;
    let table_absent = existing_table.is_none();
    let mut transaction = if let Some(table) = existing_table {
        PreparedReferenceTransaction::prepare_existing(
            table,
            source,
            Some(&previous_payload),
            &patches,
            &nodes,
            external_owner,
        )
    } else {
        let schema = world.resource::<FieldMapResource>().reference_schema();
        PreparedReferenceTransaction::prepare_new_script_table(
            schema,
            entity,
            source,
            &previous_payload,
            &patches,
            &nodes,
        )
    }
    .map_err(super::transaction::map_transaction_error)?;
    let roots = collect_script_roots(
        world,
        entity,
        transaction.staged_table(),
        Some((identity, transaction.source_payload())),
    )?;
    transaction
        .stage_mark_and_sweep(&roots)
        .map_err(super::transaction::map_transaction_error)?;
    let (staged_dynamic, dynamic_commits) = stage_script_dynamic(
        world,
        entity,
        &blob,
        &field_ids,
        &previous_payload,
        transaction.source_payload(),
    )?;
    let fixed_changed = previous_payload.fixed() != transaction.source_payload().fixed();
    let changed = fixed_changed || dynamic_commits.iter().any(|entry| entry.2);
    let revision_commit = world
        .resource::<ScriptPacketRevisionStore>()
        .prepare_commit_patch(
            identity,
            Some((transaction.source_payload().fixed().to_vec(), fixed_changed)),
            &dynamic_commits,
            changed,
        )
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    let predicted = revision_commit.result();
    let created_table = table_absent && !transaction.staged_table().is_empty();
    let no_table = table_absent && transaction.staged_table().is_empty();
    let lock = if table_absent {
        TransactionLock::Table {
            entity_bits: request.owner.entity_bits,
            table_owner_id: 0,
        }
    } else {
        TransactionLock::Table {
            entity_bits: request.owner.entity_bits,
            table_owner_id: transaction.base_owner().get(),
        }
    };
    Ok(PreparedEntry {
        owner: request.owner,
        expiry_dispatch_serial: active_serial,
        lock,
        staged_bytes: staged_bytes(&transaction)?,
        transaction,
        source: PreparedSource::Script {
            identity,
            attachment_identity,
            topology_revision,
            previous_payload,
            staged_dynamic,
            revisions: revision_commit,
        },
        expected_owner_revision: request.expected_owner_revision,
        expected_graph_revision: request.expected_graph_revision,
        predicted_owner_revision: predicted.owner_revision,
        predicted_fixed_revision: predicted.fixed_revision,
        created_table,
        no_table,
        mutation_field_ids,
    })
}

fn prepare_reference(
    world: &mut World,
    request: PrepareSourceRecord,
    decoded_patches: &[DecodedPatch],
    decoded_nodes: &[DecodedNode],
    active_serial: u64,
) -> PacketResult<PreparedEntry> {
    let entity = entity_from_bits(request.owner.entity_bits);
    let reference_id = ReferenceId::new(request.owner.reference_id)
        .map_err(|error| PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string()))?;
    let (entry, blob, field_ids, graph_revision, table_owner) = {
        let table = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "reference table is absent")
            })?;
        if table.owner().get() != request.owner.table_owner_id {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table owner changed before PREPARE",
            ));
        }
        let entry = table.get(reference_id).cloned().ok_or_else(|| {
            PacketFailure::new(PacketStatus::NotFound, "reference source is absent")
        })?;
        if entry.concrete_type_id() != request.owner.concrete_type_id
            || entry.layout_id().get() != request.owner.layout_id
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference source type or layout changed before PREPARE",
            ));
        }
        let fields = world.resource::<FieldMapResource>();
        let blob = fields
            .reference_type_by_id(entry.concrete_type_id())
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "reference source metadata is absent",
                )
            })?
            .field_blob
            .clone();
        let field_ids = fields
            .reference_packet_field_ids(entry.concrete_type_id())
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?
            .clone();
        (
            entry,
            blob,
            field_ids,
            table.graph_revision(),
            table.owner(),
        )
    };
    if entry.owner_revision() != request.expected_owner_revision {
        return Err(revision_conflict(
            "reference source owner revision changed before PREPARE",
        ));
    }
    if graph_revision != request.expected_graph_revision {
        return Err(revision_conflict("reference graph changed before PREPARE"));
    }
    let patches = build_mutation_patches(
        world,
        request.owner.owner_kind,
        &blob,
        &field_ids,
        entry.payload(),
        ScriptOwnerIdentity {
            entity_bits: 0,
            type_id: 0,
        },
        Some(&entry),
        entry.fixed_revision(),
        decoded_patches,
    )?;
    let mutation_field_ids = changed_field_ids(&patches, &field_ids)?;
    let nodes = build_nodes(world, decoded_nodes)?;
    let source = ReferenceMutationSource::reference(entry.concrete_type_id(), reference_id);
    let table = world
        .get_component::<ScriptReferenceTable>(entity)
        .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "reference table is absent"))?;
    let mut transaction = PreparedReferenceTransaction::prepare_existing(
        table,
        source,
        None,
        &patches,
        &nodes,
        external_owner(request.external_table_owner_id)?,
    )
    .map_err(super::transaction::map_transaction_error)?;
    let roots = collect_script_roots(world, entity, transaction.staged_table(), None)?;
    transaction
        .stage_mark_and_sweep(&roots)
        .map_err(super::transaction::map_transaction_error)?;
    let staged_source = transaction
        .staged_table()
        .get(reference_id)
        .ok_or_else(|| {
            PacketFailure::new(
                PacketStatus::InvalidPacket,
                "PREPARE would collect its reference mutation source",
            )
        })?;
    let predicted_owner_revision = staged_source.owner_revision();
    let predicted_fixed_revision = staged_source.fixed_revision();
    Ok(PreparedEntry {
        owner: request.owner,
        expiry_dispatch_serial: active_serial,
        lock: TransactionLock::Table {
            entity_bits: request.owner.entity_bits,
            table_owner_id: table_owner.get(),
        },
        staged_bytes: staged_bytes(&transaction)?,
        transaction,
        source: PreparedSource::Reference { reference_id },
        expected_owner_revision: request.expected_owner_revision,
        expected_graph_revision: request.expected_graph_revision,
        predicted_owner_revision,
        predicted_fixed_revision,
        created_table: false,
        no_table: false,
        mutation_field_ids,
    })
}

fn changed_field_ids(
    patches: &[ReferenceMutationPatch],
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
) -> PacketResult<Vec<u32>> {
    let mut changed = patches
        .iter()
        .filter(|patch| patch.expected() != patch.replacement())
        .map(|patch| {
            field_ids.id_for_name(patch.field_name()).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "mutation patch has no deterministic field ID",
                )
            })
        })
        .collect::<PacketResult<Vec<_>>>()?;
    changed.sort_unstable();
    changed.dedup();
    Ok(changed)
}

#[allow(clippy::too_many_arguments)]
fn build_mutation_patches(
    world: &World,
    owner_kind: OwnerKind,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    payload: &ReferencePayload,
    script_identity: ScriptOwnerIdentity,
    reference_entry: Option<&acacia_scripting_core::ReferenceEntry>,
    fixed_revision: u64,
    decoded: &[DecodedPatch],
) -> PacketResult<Vec<ReferenceMutationPatch>> {
    let mut patches = decoded
        .iter()
        .map(|patch| {
            let assignment = field_ids
                .assignments()
                .get(patch.wire.field_id.saturating_sub(1) as usize)
                .filter(|assignment| assignment.id == patch.wire.field_id)
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::InvalidPacket, "PREPARE field ID is unknown")
                })?;
            let (expected, revision) = match assignment.storage {
                FieldStorage::Fixed => {
                    let metadata = blob
                        .fields
                        .iter()
                        .find(|field| field.name == assignment.canonical_name)
                        .ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "PREPARE fixed field metadata is absent",
                            )
                        })?;
                    if metadata.type_tag != FIELD_TAG_REFERENCE_RID {
                        return Err(PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            "PREPARE fixed patch does not target a RID field",
                        ));
                    }
                    let width = element_fixed_size(metadata.type_tag).ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "PREPARE fixed RID field has no wire width",
                        )
                    })?;
                    let start = usize::from(metadata.ecs_offset);
                    let end = start.checked_add(width).ok_or_else(|| {
                        PacketFailure::new(PacketStatus::Internal, "fixed RID range overflow")
                    })?;
                    (
                        payload.fixed().get(start..end).ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "fixed RID lies outside its owner payload",
                            )
                        })?,
                        fixed_revision,
                    )
                }
                FieldStorage::Dynamic => {
                    let metadata = blob
                        .dynamic_fields
                        .iter()
                        .find(|field| field.name == assignment.canonical_name)
                        .ok_or_else(|| {
                            PacketFailure::new(
                                PacketStatus::Internal,
                                "PREPARE dynamic field metadata is absent",
                            )
                        })?;
                    if !metadata.contains_reference_rid() {
                        return Err(PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            "PREPARE dynamic patch does not target a RID-bearing field",
                        ));
                    }
                    let revision = match owner_kind {
                        OwnerKind::Script => world
                            .resource::<ScriptPacketRevisionStore>()
                            .field_revision(script_identity, patch.wire.field_id),
                        OwnerKind::Reference => reference_entry
                            .and_then(|entry| entry.dynamic_revision(&assignment.canonical_name)),
                    }
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::Internal,
                            "PREPARE dynamic field revision is absent",
                        )
                    })?;
                    (
                        payload
                            .dynamic()
                            .get(&assignment.canonical_name)
                            .map(Vec::as_slice)
                            .ok_or_else(|| {
                                PacketFailure::new(
                                    PacketStatus::Internal,
                                    "PREPARE dynamic field payload is absent",
                                )
                            })?,
                        revision,
                    )
                }
            };
            if patch.wire.expected_field_revision != revision {
                return Err(revision_conflict(
                    "reference-bearing field changed before PREPARE",
                ));
            }
            Ok(ReferenceMutationPatch::new(
                assignment.canonical_name.clone(),
                expected.to_vec(),
                patch.replacement.clone(),
            ))
        })
        .collect::<PacketResult<Vec<_>>>()?;
    patches.sort_by(|left, right| {
        left.field_name()
            .encode_utf16()
            .cmp(right.field_name().encode_utf16())
    });
    Ok(patches)
}

fn build_nodes(world: &World, decoded: &[DecodedNode]) -> PacketResult<Vec<DetachedReferenceNode>> {
    let fields = world.resource::<FieldMapResource>();
    let schema = fields.reference_schema();
    decoded
        .iter()
        .map(|node| {
            let layout_id = schema
                .reference_layout_id(node.wire.concrete_type_id)
                .ok_or_else(|| {
                    PacketFailure::new(
                        PacketStatus::NotFound,
                        "PREPARE adoption reference type is unknown",
                    )
                })?
                .get();
            if layout_id != node.wire.expected_layout_id {
                return Err(PacketFailure::new(
                    PacketStatus::IdentityMismatch,
                    "PREPARE adoption reference layout changed",
                ));
            }
            let field_ids = fields
                .reference_packet_field_ids(node.wire.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error))?;
            let mut dynamic = BTreeMap::new();
            for field in &node.fields {
                let assignment = field_ids
                    .assignments()
                    .get(field.wire.field_id.saturating_sub(1) as usize)
                    .filter(|assignment| assignment.id == field.wire.field_id)
                    .ok_or_else(|| {
                        PacketFailure::new(
                            PacketStatus::InvalidPacket,
                            "PREPARE adoption field ID is unknown",
                        )
                    })?;
                if assignment.storage != FieldStorage::Dynamic
                    || dynamic
                        .insert(assignment.canonical_name.clone(), field.data.clone())
                        .is_some()
                {
                    return Err(PacketFailure::new(
                        PacketStatus::InvalidPacket,
                        "PREPARE adoption fields must be unique dynamic fields",
                    ));
                }
            }
            let payload = ReferencePayload::new(node.fixed.clone(), dynamic);
            schema
                .canonicalize_reference_payload(node.wire.concrete_type_id, &payload)
                .map_err(|error| {
                    PacketFailure::new(PacketStatus::InvalidPacket, error.to_string())
                })?;
            Ok(DetachedReferenceNode::new(
                node.wire.concrete_type_id,
                payload,
            ))
        })
        .collect()
}

fn collect_script_roots(
    world: &mut World,
    entity: acacia_core::Entity,
    table: &ScriptReferenceTable,
    replacement: Option<(ScriptOwnerIdentity, &ReferencePayload)>,
) -> PacketResult<Vec<ReferenceRoot>> {
    if world
        .get_component::<PendingScriptFields>(entity)
        .is_some_and(|pending| !pending.is_empty())
    {
        return table
            .iter()
            .map(|(id, _)| {
                table.root(id).map_err(|error| {
                    PacketFailure::new(PacketStatus::InvalidPacket, error.to_string())
                })
            })
            .collect();
    }

    let stored = world
        .get_resource::<ManagedScriptStore>()
        .map(|store| {
            store
                .scripts_for_entity(entity)
                .map(|(type_id, _)| type_id)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let mut roots = BTreeSet::new();
    for type_id in stored {
        let blob = world
            .resource::<FieldMapResource>()
            .get_by_id(type_id.0)
            .cloned()
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::Internal, "attached script metadata is absent")
            })?;
        let payload = if replacement
            .as_ref()
            .is_some_and(|(identity, _)| identity.type_id == blob.type_id)
        {
            replacement
                .as_ref()
                .map(|(_, payload)| (*payload).clone())
                .expect("replacement presence was checked")
        } else {
            let fixed = copy_fixed(world, entity, type_id, blob.blob_size as usize)?;
            script_payload(world, entity, &blob, fixed)?
        };
        for root in table
            .roots_from_script_payload(blob.type_id, &payload)
            .map_err(|error| PacketFailure::new(PacketStatus::InvalidPacket, error.to_string()))?
        {
            roots.insert(root.id());
        }
    }
    roots
        .into_iter()
        .map(|id| {
            table
                .root(id)
                .map_err(|error| PacketFailure::new(PacketStatus::InvalidPacket, error.to_string()))
        })
        .collect()
}

fn script_dynamic_versions(
    world: &World,
    entity: acacia_core::Entity,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
) -> PacketResult<Vec<(u32, u64)>> {
    let dynamic = world
        .get_resource::<ManagedScriptStore>()
        .and_then(|store| store.dynamic_fields(entity));
    blob.dynamic_fields
        .iter()
        .map(|metadata| {
            let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic field has no deterministic ID",
                )
            })?;
            Ok((
                field_id,
                dynamic
                    .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                    .map_or(0, |value| value.version),
            ))
        })
        .collect()
}

fn stage_script_dynamic(
    world: &World,
    entity: acacia_core::Entity,
    blob: &FieldBlobEntry,
    field_ids: &acacia_scripting_core::script_packet::DeterministicFieldIds,
    previous: &ReferencePayload,
    next: &ReferencePayload,
) -> PacketResult<(Option<DynamicScriptFields>, Vec<(u32, u64, bool)>)> {
    let writes = blob
        .dynamic_fields
        .iter()
        .filter_map(|field| {
            let previous = previous.dynamic().get(&field.name)?;
            let next = next.dynamic().get(&field.name)?;
            (previous != next)
                .then_some((field.name.clone(), DynamicFieldValue::binary(next.clone())))
        })
        .collect::<Vec<_>>();
    let staged = if writes.is_empty() {
        None
    } else {
        let mut fields = world
            .get_resource::<ManagedScriptStore>()
            .and_then(|store| store.dynamic_fields(entity))
            .map(|fields| fields.clone_script(blob.type_id))
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic storage is absent before PREPARE",
                )
            })?;
        fields.set_batch(blob.type_id, writes);
        Some(fields)
    };
    let committed = blob
        .dynamic_fields
        .iter()
        .map(|metadata| {
            let field_id = field_ids.id_for_name(&metadata.name).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "script dynamic field has no deterministic ID",
                )
            })?;
            let changed =
                previous.dynamic().get(&metadata.name) != next.dynamic().get(&metadata.name);
            let version = staged
                .as_ref()
                .or_else(|| {
                    world
                        .get_resource::<ManagedScriptStore>()
                        .and_then(|store| store.dynamic_fields(entity))
                })
                .and_then(|fields| fields.get(blob.type_id, &metadata.name))
                .map_or(0, |value| value.version);
            Ok((field_id, version, changed))
        })
        .collect::<PacketResult<Vec<_>>>()?;
    Ok((staged, committed))
}

fn external_owner(raw: u64) -> PacketResult<Option<ReferenceOwnerId>> {
    if raw == 0 {
        Ok(None)
    } else {
        ReferenceOwnerId::new(raw)
            .map(Some)
            .map_err(|error| PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string()))
    }
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}
