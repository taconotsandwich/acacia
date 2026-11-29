use std::collections::HashSet;

use acacia_ecs::World;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::revision::ScriptStorageEpoch;
use acacia_scripting_core::script_packet::transaction::{PreparedCommitHandle, terminal_digest};
use acacia_scripting_core::script_packet::wire::{
    CommitBody, CommitHandleRecord, CommitReceipt, PacketHeader, PacketStatus, PacketView,
    WireRange, WireRecord,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {acacia_script_fields::ScriptReferenceTable, acacia_scripting_core::ManagedScriptStore};

use super::super::handles::collect_live_gc_handles;
use super::decode::{PacketFailure, PacketResult, ResponseEncoder, validate_top_level};
use super::fetch::{copy_fixed, script_payload};
use super::owner::{ScriptPacketRevisionStore, entity_from_bits};
use super::transaction::{
    PreparedEntry, PreparedScriptSource, PreparedSource, PreparedTransactionRegistry,
    digest_from_wire, map_transaction_error, require_active_serial, require_entry_serial,
};

const _: () = assert!(CommitReceipt::SIZE <= CommitBody::SIZE);

struct CommitTargets {
    table: Option<*mut ScriptReferenceTable>,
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
    let entry = world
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
    let entity = entity_from_bits(entry.owner.entity_bits);
    let prepared = (|| {
        let transaction = entry
            .transaction
            .validated_commit(
                digest_from_wire(body.plan_digest),
                digest_from_wire(body.retirement_ack_digest),
                body.validated_retirement_count,
                &commit_handles,
            )
            .map_err(map_transaction_error)?;
        let adopted_count = u32::try_from(entry.transaction.adoptions().len()).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "adoption count exceeds u32")
        })?;
        let retired_count = u32::try_from(entry.transaction.retirements().len()).map_err(|_| {
            PacketFailure::new(PacketStatus::LimitExceeded, "retirement count exceeds u32")
        })?;
        let (table_commit, source_payload) = if entry.no_table {
            let (_, payload) = transaction
                .into_new_table()
                .map_err(map_transaction_error)?;
            (TableCommit::None, payload)
        } else if entry.created_table {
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
                .into_committed_existing(&live)
                .map_err(map_transaction_error)?;
            (TableCommit::Existing(table), payload)
        };
        let (owner_revision, fixed_revision) = match &entry.source {
            PreparedSource::Script(_) => (
                entry.predicted_owner_revision,
                entry.predicted_fixed_revision,
            ),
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
        if owner_revision != entry.predicted_owner_revision
            || fixed_revision != entry.predicted_fixed_revision
        {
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
        let source_changed = match &entry.source {
            PreparedSource::Script(script) => script.previous_payload != source_payload,
            PreparedSource::Reference { .. } => false,
        };
        let table_changed = match &table_commit {
            TableCommit::Created(_) => true,
            TableCommit::Existing(table) => {
                let live = world
                    .get_component::<ScriptReferenceTable>(entity)
                    .expect("existing commit target was preflighted");
                table.revision() != live.revision()
                    || table.graph_revision() != live.graph_revision()
            }
            TableCommit::None => false,
        };
        let receipt = CommitReceipt {
            owner_revision,
            fixed_revision,
            graph_revision,
            table_owner_id,
            adopted_count,
            retired_count,
            terminal_digest: terminal_digest(
                entry.transaction.digest(),
                owner_revision,
                fixed_revision,
                graph_revision,
                table_owner_id,
                adopted_count,
                retired_count,
            ),
        };
        let response_epoch = world.resource::<ScriptStorageEpoch>().get();
        let mut response = ResponseEncoder::new::<CommitReceipt>(
            view.header(),
            transaction_id,
            response_epoch,
            1,
        )?;
        response.set_top_record(0, &receipt)?;
        Ok((
            table_commit,
            source_payload,
            response.finish()?,
            source_changed || table_changed,
        ))
    })();
    let (table_commit, source_payload, mut response, changed) = match prepared {
        Ok(prepared) => prepared,
        Err(failure) => {
            world
                .resource_mut::<PreparedTransactionRegistry>()
                .restore(transaction_id, entry);
            return Err(failure);
        }
    };

    if changed {
        let advanced = match super::advance_packet_mutation_epoch(world) {
            Ok(advanced) => advanced,
            Err(error) => {
                world
                    .resource_mut::<PreparedTransactionRegistry>()
                    .restore(transaction_id, entry);
                return Err(PacketFailure::new(
                    PacketStatus::Internal,
                    error.to_string(),
                ));
            }
        };
        let mut header = PacketHeader::decode(&response)
            .expect("freshly encoded COMMIT response header is invalid");
        header.storage_epoch = advanced.get();
        header
            .encode(&mut response)
            .expect("claimed storage epoch invalidated COMMIT response header");
    }
    let PreparedEntry {
        owner: mutation_owner,
        source,
        mutation_field_ids,
        ..
    } = entry;
    if let PreparedSource::Script(script) = source {
        let PreparedScriptSource {
            identity,
            staged_dynamic,
            revisions,
            ..
        } = *script;
        world
            .resource_mut::<ScriptPacketRevisionStore>()
            .apply_prepared(revisions);
        let script_type_id = ScriptTypeId(identity.type_id);
        let store = world.resource_mut::<ManagedScriptStore>();
        let fixed_fields = store
            .fixed_fields_mut(entity, script_type_id)
            .expect("script storage was preflighted immediately before COMMIT");
        if fixed_fields != source_payload.fixed() {
            fixed_fields.copy_from_slice(source_payload.fixed());
        }
        if let Some(staged) = staged_dynamic {
            store
                .dynamic_fields_mut(entity)
                .expect("script dynamic storage was preflighted immediately before COMMIT")
                .replace_script_from(identity.type_id, staged);
        }
    }
    match table_commit {
        TableCommit::Existing(table) => {
            // SAFETY: this arm only exists when the entry has neither `created_table` nor
            // `no_table`, which is exactly when `preflight_targets` stored `Some` pointer from
            // `get_component_mut` for this entity's `ScriptReferenceTable`. Since then the world
            // has only been read through `get_component` and mutated through resources, which live
            // outside archetype storage: no component was added or removed and no entity despawned,
            // so the column element has not moved, is still initialized, and no reference to it is
            // live while `replace` writes the committed table.
            unsafe {
                targets
                    .table
                    .expect("existing table target was preflighted")
                    .replace(table)
            };
        }
        TableCommit::Created(table) => {
            ScriptReferenceTable::register(world);
            world.add_component(entity, table);
        }
        TableCommit::None => {}
    }
    if changed {
        if mutation_field_ids.is_empty() {
            super::publish_owner_resync(world, mutation_owner);
        } else {
            super::publish_field_mutations(world, mutation_owner, mutation_field_ids);
        }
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
    let live = collect_live_gc_handles(world)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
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
        PreparedSource::Script(script) => {
            let PreparedScriptSource {
                identity,
                attachment_identity,
                topology_revision,
                previous_payload,
                ..
            } = script.as_ref();
            let fixed_length = {
                let types = world.resource::<ScriptTypeMap>();
                let info = types
                    .get(ScriptTypeId(identity.type_id))
                    .ok_or_else(|| revision_conflict("script source registration vanished"))?;
                info.field_blob_size
            };
            let script_type_id = ScriptTypeId(identity.type_id);
            let store = world.resource::<ManagedScriptStore>();
            let attached = store.topology_revision() == *topology_revision
                && store.get(entity, script_type_id).is_some_and(|entry| {
                    entry.slot().gc_handle != 0
                        && entry.attachment_identity() == *attachment_identity
                });
            if !attached {
                return Err(revision_conflict("script source detached after PREPARE"));
            }
            let blob = world
                .resource::<FieldMapResource>()
                .get_by_id(identity.type_id)
                .cloned()
                .ok_or_else(|| revision_conflict("script source metadata vanished"))?;
            let fixed = copy_fixed(world, entity, script_type_id, fixed_length)?;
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
    if let PreparedSource::Script(script) = &entry.source {
        let PreparedScriptSource {
            identity,
            attachment_identity,
            topology_revision,
            staged_dynamic,
            ..
        } = script.as_ref();
        let store = world.resource::<ManagedScriptStore>();
        let attached = store.topology_revision() == *topology_revision
            && store
                .get(entity, ScriptTypeId(identity.type_id))
                .is_some_and(|entry| {
                    entry.slot().gc_handle != 0
                        && entry.attachment_identity() == *attachment_identity
                });
        if !attached {
            return Err(revision_conflict("script storage vanished before COMMIT"));
        }
        if staged_dynamic.is_some() && store.dynamic_fields(entity).is_none() {
            return Err(revision_conflict(
                "script dynamic storage vanished before COMMIT",
            ));
        }
    }
    Ok(CommitTargets { table })
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}
