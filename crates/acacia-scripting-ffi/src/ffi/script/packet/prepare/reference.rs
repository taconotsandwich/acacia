use acacia_ecs::World;
use acacia_script_fields::ScriptReferenceTable;
use acacia_script_fields::field_map::FieldMapResource;
use acacia_script_fields::reference_table::{mutation::ReferenceMutationSource, types::ReferenceId};
use acacia_scripting_core::script_packet::transaction::PreparedReferenceTransaction;
use acacia_scripting_core::script_packet::wire::{PacketStatus, PrepareSourceRecord};

use super::super::decode::{PacketFailure, PacketResult};
use super::super::owner::{ScriptOwnerIdentity, entity_from_bits};
use super::super::transaction::{PreparedEntry, PreparedSource, TransactionLock, staged_bytes};

use super::mutation::{
    build_mutation_patches, build_nodes, changed_field_ids, collect_script_roots, external_owner, revision_conflict,
};
use super::{DecodedNode, DecodedPatch};

pub(super) fn prepare_reference(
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
            .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "reference table is absent"))?;
        if table.owner().value() != request.owner.table_owner_id {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table owner changed before PREPARE",
            ));
        }
        let entry = table
            .get(reference_id)
            .cloned()
            .ok_or_else(|| PacketFailure::new(PacketStatus::NotFound, "reference source is absent"))?;
        if entry.concrete_type_id() != request.owner.concrete_type_id
            || entry.layout_id().value() != request.owner.layout_id
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference source type or layout changed before PREPARE",
            ));
        }
        let fields = world.resource::<FieldMapResource>();
        let blob = fields
            .reference_type_by_id(entry.concrete_type_id())
            .ok_or_else(|| PacketFailure::new(PacketStatus::Internal, "reference source metadata is absent"))?
            .field_blob
            .clone();
        let field_ids = fields
            .reference_packet_field_ids(entry.concrete_type_id())
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?
            .clone();
        (entry, blob, field_ids, table.graph_revision(), table.owner())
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
        ScriptOwnerIdentity::from(request.owner),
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
        &table,
        source,
        None,
        &patches,
        &nodes,
        external_owner(request.external_table_owner_id)?,
    )
    .map_err(super::super::transaction::map_transaction_error)?;
    drop(table);
    let roots = collect_script_roots(world, entity, transaction.staged_table(), None)?;
    transaction
        .stage_mark_and_sweep(&roots)
        .map_err(super::super::transaction::map_transaction_error)?;
    let staged_source = transaction.staged_table().get(reference_id).ok_or_else(|| {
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
            table_owner_id: table_owner.value(),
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
