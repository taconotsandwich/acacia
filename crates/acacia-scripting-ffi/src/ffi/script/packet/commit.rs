use std::collections::HashSet;

use acacia_ecs::World;
use acacia_scripting_core::field_map::FieldMapResource;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::revision::ScriptStorageEpoch;
use acacia_scripting_core::script_packet::transaction::{terminal_digest, PreparedCommitHandle};
use acacia_scripting_core::script_packet::wire::{
    CommitBody, CommitHandleRecord, CommitReceipt, PacketHeader, PacketStatus, PacketView,
    WireRange, WireRecord,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{DynamicScriptFields, ScriptReferenceTable};

use super::decode::{validate_top_level, PacketFailure, PacketResult, ResponseEncoder};
use super::fetch::{copy_fixed, script_payload};
use super::install::live_handles;
use super::owner::{entity_from_bits, ScriptPacketRevisionStore};
use super::transaction::{
    digest_from_wire, map_transaction_error, require_active_serial, require_entry_serial,
    PreparedEntry, PreparedSource, PreparedTransactionRegistry,
};

const _: () = assert!(CommitReceipt::SIZE <= CommitBody::SIZE);

struct CommitTargets {
    table: Option<*mut ScriptReferenceTable>,
    fixed: Option<*mut u8>,
    dynamic: Option<*mut DynamicScriptFields>,
}

enum TableCommit {
    Existing(ScriptReferenceTable),
    Created(ScriptReferenceTable),
    None,
}

pub(super) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    let bodies = validate_top_level::<CommitBody>(view)?;
    if bodies.len() != 1 {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "COMMIT requires exactly one body record",
        ));
    }
    let body = bodies[0];
    let handles = decode_handles(view, body)?;
    let active_serial = require_active_serial(world)?;
    let transaction_id = view.header().transaction_id;
    let commit_handles = handles
        .iter()
        .map(|handle| {
            PreparedCommitHandle::new(
                handle.local_reference_id,
                handle.gc_handle,
                handle.table_owner_id,
                handle.final_reference_id,
                handle.concrete_type_id,
                handle.layout_id,
            )
        })
        .collect::<Vec<_>>();
    let mut entry = world
        .resource_mut::<PreparedTransactionRegistry>()
        .remove(transaction_id)?;
    let targets = match (|| {
        require_entry_serial(&entry, active_serial)?;
        preflight_live(world, &entry)?;
        validate_global_handles(world, &handles)?;
        preflight_targets(world, &entry)
    })() {
        Ok(targets) => targets,
        Err(failure) => {
            world
                .resource_mut::<PreparedTransactionRegistry>()
                .restore(transaction_id, entry);
            return Err(failure);
        }
    };
    if let Err(error) = entry.transaction.validate_commit(
        digest_from_wire(body.plan_digest),
        digest_from_wire(body.retirement_ack_digest),
        body.validated_retirement_count,
        &commit_handles,
    ) {
        world
            .resource_mut::<PreparedTransactionRegistry>()
            .restore(transaction_id, entry);
        return Err(map_transaction_error(error));
    }

    let adopted_count = entry.transaction.adoptions().len();
    let retired_count = entry.transaction.retirements().len();
    let plan_digest = entry.transaction.digest();
    let expected_owner_revision = entry.predicted_owner_revision;
    let expected_fixed_revision = entry.predicted_fixed_revision;
    let created_table = entry.created_table;
    let no_table = entry.no_table;
    let entity = entity_from_bits(entry.owner.entity_bits);
    let PreparedEntry {
        transaction,
        source,
        predicted_owner_revision,
        predicted_fixed_revision,
        ..
    } = entry;
    let (table_commit, source_payload) = if no_table {
        let (_, payload) = transaction
            .into_new_table()
            .map_err(map_transaction_error)?;
        (TableCommit::None, payload)
    } else if created_table {
        let (table, payload) = transaction
            .into_new_table()
            .map_err(map_transaction_error)?;
        (TableCommit::Created(table), payload)
    } else {
        let live = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::RevisionConflict,
                    "reference table vanished before COMMIT",
                )
            })?;
        let (table, payload) = transaction
            .into_committed_existing(live)
            .map_err(map_transaction_error)?;
        (TableCommit::Existing(table), payload)
    };
    let (owner_revision, fixed_revision) = match &source {
        PreparedSource::Script { .. } => (predicted_owner_revision, predicted_fixed_revision),
        PreparedSource::Reference { reference_id } => {
            let table = match &table_commit {
                TableCommit::Existing(table) | TableCommit::Created(table) => table,
                TableCommit::None => {
                    return Err(PacketFailure::new(
                        PacketStatus::Internal,
                        "reference source commit omitted its table",
                    ));
                }
            };
            let source = table.get(*reference_id).ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::Internal,
                    "reference source is absent from committed table",
                )
            })?;
            (source.owner_revision(), source.fixed_revision())
        }
    };
    if owner_revision != expected_owner_revision || fixed_revision != expected_fixed_revision {
        return Err(PacketFailure::new(
            PacketStatus::Internal,
            "committed source revisions disagree with PREPARE",
        ));
    }
    let (graph_revision, table_owner_id) = match &table_commit {
        TableCommit::Existing(table) | TableCommit::Created(table) => {
            (table.graph_revision(), table.owner().get())
        }
        TableCommit::None => (1, 0),
    };
    let source_changed = match &source {
        PreparedSource::Script {
            previous_payload, ..
        } => previous_payload != &source_payload,
        PreparedSource::Reference { .. } => false,
    };
    let table_changed = match &table_commit {
        TableCommit::Created(_) => true,
        TableCommit::Existing(table) => {
            let live = world
                .get_component::<ScriptReferenceTable>(entity)
                .expect("existing commit target was preflighted");
            table.revision() != live.revision() || table.graph_revision() != live.graph_revision()
        }
        TableCommit::None => false,
    };
    let changed = source_changed || table_changed;
    let response_epoch = world.resource::<ScriptStorageEpoch>().get();
    let receipt = CommitReceipt {
        owner_revision,
        fixed_revision,
        graph_revision,
        table_owner_id,
        adopted_count: u32::try_from(adopted_count).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "adoption count exceeds u32")
        })?,
        retired_count: u32::try_from(retired_count).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "retirement count exceeds u32")
        })?,
        terminal_digest: terminal_digest(
            plan_digest,
            owner_revision,
            fixed_revision,
            graph_revision,
            table_owner_id,
            u32::try_from(adopted_count).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "adoption count exceeds u32")
            })?,
            u32::try_from(retired_count).map_err(|_| {
                PacketFailure::new(PacketStatus::LimitExceeded, "retirement count exceeds u32")
            })?,
        ),
    };
    let mut response =
        ResponseEncoder::new::<CommitReceipt>(view.header(), transaction_id, response_epoch, 1)?;
    response.set_top_record(0, &receipt)?;
    let mut response = response.finish()?;

    if changed {
        let advanced = world
            .resource_mut::<ScriptStorageEpoch>()
            .advance()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
        let mut header = PacketHeader::decode(&response)
            .expect("freshly encoded COMMIT response header is invalid");
        header.storage_epoch = advanced.get();
        header
            .encode(&mut response)
            .expect("claimed storage epoch invalidated COMMIT response header");
    }
    if let PreparedSource::Script {
        staged_dynamic,
        revisions,
        ..
    } = source
    {
        world
            .resource_mut::<ScriptPacketRevisionStore>()
            .apply_prepared(revisions);
        if let Some(pointer) = targets.fixed {
            unsafe { std::slice::from_raw_parts_mut(pointer, source_payload.fixed().len()) }
                .copy_from_slice(source_payload.fixed());
        }
        if let (Some(pointer), Some(staged)) = (targets.dynamic, staged_dynamic) {
            unsafe { pointer.replace(staged) };
        }
    }
    match table_commit {
        TableCommit::Existing(table) => {
            unsafe {
                targets
                    .table
                    .expect("existing table target was preflighted")
                    .replace(table)
            };
        }
        TableCommit::Created(table) => world.add_component(entity, table),
        TableCommit::None => {}
    }
    Ok(response)
}

fn decode_handles(
    view: &PacketView<'_>,
    body: CommitBody,
) -> PacketResult<Vec<CommitHandleRecord>> {
    let handles = view.records::<CommitHandleRecord>(
        body.handles_offset,
        body.handle_count,
        "COMMIT handles",
    )?;
    view.validate_canonical_subranges(
        WireRange::bytes(
            view.header().payload_offset,
            view.header().payload_length,
            "COMMIT payload",
        )?,
        &[WireRange::records::<CommitHandleRecord>(
            body.handles_offset,
            body.handle_count,
            "COMMIT handles",
        )?],
    )?;
    if handles
        .windows(2)
        .any(|pair| pair[0].local_reference_id >= pair[1].local_reference_id)
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "COMMIT handles must be unique and ascending by local ID",
        ));
    }
    Ok(handles)
}

fn validate_global_handles(world: &World, handles: &[CommitHandleRecord]) -> PacketResult<()> {
    let live = live_handles(world)?;
    let mut claimed = HashSet::new();
    if let Some(handle) = handles
        .iter()
        .find(|handle| live.contains(&handle.gc_handle) || !claimed.insert(handle.gc_handle))
    {
        return Err(PacketFailure::new(
            PacketStatus::HandleRejected,
            format!(
                "COMMIT GC handle {:#018x} aliases a live or requested handle",
                handle.gc_handle
            ),
        ));
    }
    Ok(())
}

fn preflight_live(world: &mut World, entry: &PreparedEntry) -> PacketResult<()> {
    let entity = entity_from_bits(entry.owner.entity_bits);
    if !world.is_alive(entity) {
        return Err(revision_conflict("transaction source entity is dead"));
    }
    if entry.created_table || entry.no_table {
        if world
            .get_component::<ScriptReferenceTable>(entity)
            .is_some()
        {
            return Err(revision_conflict("reference table appeared after PREPARE"));
        }
    } else {
        let table = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| revision_conflict("reference table vanished after PREPARE"))?;
        if table.owner() != entry.transaction.base_owner()
            || table.revision() != entry.transaction.base_revision()
            || table.graph_revision() != entry.expected_graph_revision
        {
            return Err(revision_conflict("reference table changed after PREPARE"));
        }
    }
    match &entry.source {
        PreparedSource::Script {
            identity,
            fixed_component,
            previous_payload,
            ..
        } => {
            let (script_component, fixed_length) = {
                let types = world.resource::<ScriptTypeMap>();
                let info = types
                    .get(ScriptTypeId(identity.type_id))
                    .ok_or_else(|| revision_conflict("script source registration vanished"))?;
                (info.component_id, info.field_blob_size)
            };
            if !world.has_component_by_id(entity, script_component) {
                return Err(revision_conflict("script source detached after PREPARE"));
            }
            let blob = world
                .resource::<FieldMapResource>()
                .get_by_id(identity.type_id)
                .cloned()
                .ok_or_else(|| revision_conflict("script source metadata vanished"))?;
            let fixed = copy_fixed(world, entity, *fixed_component, fixed_length)?;
            let current = script_payload(world, entity, &blob, fixed)?;
            if &current != previous_payload {
                return Err(revision_conflict(
                    "script source payload changed after PREPARE",
                ));
            }
        }
        PreparedSource::Reference { reference_id } => {
            let table = world
                .get_component::<ScriptReferenceTable>(entity)
                .ok_or_else(|| revision_conflict("reference table vanished after PREPARE"))?;
            let source = table
                .get(*reference_id)
                .ok_or_else(|| revision_conflict("reference source vanished after PREPARE"))?;
            if source.owner_revision() != entry.expected_owner_revision
                || source.concrete_type_id() != entry.owner.concrete_type_id
                || source.layout_id().get() != entry.owner.layout_id
            {
                return Err(revision_conflict("reference source changed after PREPARE"));
            }
        }
    }
    Ok(())
}

fn preflight_targets(world: &mut World, entry: &PreparedEntry) -> PacketResult<CommitTargets> {
    let entity = entity_from_bits(entry.owner.entity_bits);
    let table = if entry.created_table || entry.no_table {
        None
    } else {
        Some(
            world
                .get_component_mut::<ScriptReferenceTable>(entity)
                .map(std::ptr::from_mut)
                .ok_or_else(|| revision_conflict("reference table vanished before COMMIT"))?,
        )
    };
    let (fixed, dynamic) = match &entry.source {
        PreparedSource::Script {
            fixed_component,
            previous_payload,
            staged_dynamic,
            ..
        } => {
            let next = entry.transaction.source_payload();
            let fixed = if next.fixed() != previous_payload.fixed() && !next.fixed().is_empty() {
                let component = fixed_component.ok_or_else(|| {
                    PacketFailure::new(
                        PacketStatus::Internal,
                        "script fixed commit target is absent",
                    )
                })?;
                Some(
                    unsafe { world.get_component_ptr_mut_by_id(entity, component) }.ok_or_else(
                        || revision_conflict("script fixed storage vanished before COMMIT"),
                    )?,
                )
            } else {
                None
            };
            let dynamic = if staged_dynamic.is_some() {
                Some(
                    world
                        .get_component_mut::<DynamicScriptFields>(entity)
                        .map(std::ptr::from_mut)
                        .ok_or_else(|| {
                            revision_conflict("script dynamic storage vanished before COMMIT")
                        })?,
                )
            } else {
                None
            };
            (fixed, dynamic)
        }
        PreparedSource::Reference { .. } => (None, None),
    };
    Ok(CommitTargets {
        table,
        fixed,
        dynamic,
    })
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}
