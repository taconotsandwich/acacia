use acacia_ecs::World;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_script_fields::reference_table::mutation::ReferenceMutationSource;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::transaction::PreparedReferenceTransaction;
use acacia_scripting_core::script_packet::wire::{PacketStatus, PrepareSourceRecord};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {acacia_script_fields::ScriptReferenceTable, acacia_scripting_core::ManagedScriptStore};

use super::super::decode::{PacketFailure, PacketResult};
use super::super::fetch::{copy_fixed, script_payload};
use super::super::owner::{ScriptOwnerIdentity, ScriptPacketRevisionStore, entity_from_bits};
use super::super::transaction::{PreparedEntry, PreparedScriptSource, PreparedSource, TransactionLock, staged_bytes};

use super::mutation::{
    build_mutation_patches, build_nodes, changed_field_ids, collect_script_roots, external_owner, revision_conflict,
    script_dynamic_versions, stage_script_dynamic,
};
use super::{DecodedNode, DecodedPatch};

pub(super) fn prepare_script(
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
                .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "script source type is unknown"))?,
            fields
                .script_packet_field_ids(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?
                .clone(),
            fields
                .script_packet_layout_id(request.owner.concrete_type_id)
                .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?,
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
            .get(ScriptTypeId::from_raw_unchecked(request.owner.concrete_type_id))
            .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "script source is not registered"))?;
        info.field_blob_size
    };
    let script_type_id = ScriptTypeId::from_raw_unchecked(request.owner.concrete_type_id);
    let attachment = world.get_resource::<ManagedScriptStore>().and_then(|store| {
        let entry = store.get(entity, script_type_id)?;
        (entry.slot().gc_handle != 0).then_some((entry.attachment_identity(), store.topology_revision()))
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
    let identity = ScriptOwnerIdentity::from(request.owner);
    let observed_versions = script_dynamic_versions(world, entity, &blob, &field_ids)?;
    let observed = world
        .resource_mut::<ScriptPacketRevisionStore>()
        .observe(identity, &observed_versions)
        .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    if observed.changed {
        super::super::advance_storage_epoch(world)
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    if observed.owner_revision != request.expected_owner_revision {
        return Err(revision_conflict("script source owner revision changed before PREPARE"));
    }
    let existing_table = world.get_component::<ScriptReferenceTable>(entity);
    let actual_graph_revision = existing_table.as_deref().map_or(1, |table| table.graph_revision());
    if actual_graph_revision != request.expected_graph_revision {
        return Err(revision_conflict("script reference graph changed before PREPARE"));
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
    let mut transaction = if let Some(table) = existing_table.as_deref() {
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
    .map_err(super::super::transaction::map_transaction_error)?;
    drop(existing_table);
    let roots = collect_script_roots(
        world,
        entity,
        transaction.staged_table(),
        Some((identity, transaction.source_payload())),
    )?;
    transaction
        .stage_mark_and_sweep(&roots)
        .map_err(super::super::transaction::map_transaction_error)?;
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
        .prepare_commit_patch(identity, fixed_changed, &dynamic_commits, changed)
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
            table_owner_id: transaction.base_owner().value(),
        }
    };
    Ok(PreparedEntry {
        owner: request.owner,
        expiry_dispatch_serial: active_serial,
        lock,
        staged_bytes: staged_bytes(&transaction)?,
        transaction,
        source: PreparedSource::Script(Box::new(PreparedScriptSource {
            identity,
            attachment_identity,
            topology_revision,
            previous_payload,
            staged_dynamic,
            revisions: revision_commit,
        })),
        expected_owner_revision: request.expected_owner_revision,
        expected_graph_revision: request.expected_graph_revision,
        predicted_owner_revision: predicted.owner_revision,
        predicted_fixed_revision: predicted.fixed_revision,
        created_table,
        no_table,
        mutation_field_ids,
    })
}
