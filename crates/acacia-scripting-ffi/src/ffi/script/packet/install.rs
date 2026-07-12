use std::collections::{BTreeMap, HashMap, HashSet};

use acacia_ecs::World;
use acacia_scripting_core::reference_table::ReferenceId;
use acacia_scripting_core::script_host::GCHandle;
use acacia_scripting_core::script_packet::wire::{
    InstallHandleRecord, InstallHandleResult, OwnerKey, PacketStatus, PacketView, WireRecord,
    INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER, INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
};
use acacia_scripting_core::script_packet::ScriptStorageEpoch;
use acacia_scripting_core::ScriptReferenceTable;

use super::decode::{validate_top_level, PacketFailure, PacketResult, ResponseEncoder};
use super::owner::entity_from_bits;

const _: () = assert!(InstallHandleResult::SIZE <= InstallHandleRecord::SIZE);

struct StagedTable {
    table: ScriptReferenceTable,
    base_graph_revision: u64,
    changed: bool,
}

struct PendingResult {
    entity_bits: u64,
    winner_gc_handle: u64,
    flags: u32,
}

pub(super) fn handle(view: &PacketView<'_>, world: &mut World) -> PacketResult<Vec<u8>> {
    let records = validate_top_level::<InstallHandleRecord>(view)?;
    if records.is_empty() {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "INSTALL_HANDLES requires at least one record",
        ));
    }
    if records
        .windows(2)
        .any(|pair| compare_owner(pair[0].owner, pair[1].owner).is_ge())
    {
        return Err(PacketFailure::new(
            PacketStatus::InvalidPacket,
            "INSTALL_HANDLES owners must be unique and ascending",
        ));
    }

    let existing_handles = live_handles(world)?;
    let mut claimed_candidates = HashSet::new();
    let mut tables = BTreeMap::<u64, StagedTable>::new();
    for record in &records {
        let entity_bits = record.owner.entity_bits;
        if tables.contains_key(&entity_bits) {
            continue;
        }
        let entity = entity_from_bits(entity_bits);
        let live = world
            .get_component::<ScriptReferenceTable>(entity)
            .ok_or_else(|| {
                PacketFailure::new(PacketStatus::NotFound, "reference table is absent")
            })?;
        if live.owner().get() != record.owner.table_owner_id {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table owner identity changed",
            ));
        }
        if live.graph_revision() != record.expected_graph_revision {
            return Err(revision_conflict(
                "reference graph changed before INSTALL_HANDLES",
            ));
        }
        tables.insert(
            entity_bits,
            StagedTable {
                table: live.staged_snapshot(),
                base_graph_revision: live.graph_revision(),
                changed: false,
            },
        );
    }

    let mut pending = Vec::with_capacity(records.len());
    for record in &records {
        let staged = tables.get_mut(&record.owner.entity_bits).ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "staged reference table is absent")
        })?;
        if staged.table.owner().get() != record.owner.table_owner_id
            || staged
                .table
                .entity()
                .map(|entity| FfiEntityBits::from(entity).0)
                != Some(record.owner.entity_bits)
            || staged.base_graph_revision != record.expected_graph_revision
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference table identity changed while staging handles",
            ));
        }
        let reference_id = ReferenceId::new(record.owner.reference_id).map_err(|error| {
            PacketFailure::new(PacketStatus::IdentityMismatch, error.to_string())
        })?;
        let entry = staged.table.get(reference_id).ok_or_else(|| {
            PacketFailure::new(PacketStatus::NotFound, "reference owner is absent")
        })?;
        if entry.concrete_type_id() != record.owner.concrete_type_id
            || entry.layout_id().get() != record.owner.layout_id
        {
            return Err(PacketFailure::new(
                PacketStatus::IdentityMismatch,
                "reference type or layout identity changed",
            ));
        }
        if existing_handles.contains(&record.candidate_gc_handle)
            || !claimed_candidates.insert(record.candidate_gc_handle)
        {
            return Err(PacketFailure::new(
                PacketStatus::HandleRejected,
                "candidate GC handle aliases another reference object",
            ));
        }
        if entry.gc_handle().0 != 0 {
            pending.push(PendingResult {
                entity_bits: record.owner.entity_bits,
                winner_gc_handle: entry.gc_handle().0,
                flags: INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER,
            });
            continue;
        }
        let winner = staged
            .table
            .try_install_gc_handle(reference_id, GCHandle(record.candidate_gc_handle))
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
        if winner.0 != record.candidate_gc_handle {
            return Err(PacketFailure::new(
                PacketStatus::HandleRejected,
                "staged reference handle installation chose a foreign winner",
            ));
        }
        staged.changed = true;
        pending.push(PendingResult {
            entity_bits: record.owner.entity_bits,
            winner_gc_handle: winner.0,
            flags: INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
        });
    }

    let changed = tables.values().any(|table| table.changed);
    if changed {
        world
            .resource::<ScriptStorageEpoch>()
            .revision()
            .checked_next()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    let mut targets = HashMap::<u64, *mut ScriptReferenceTable>::new();
    for (&entity_bits, staged) in &tables {
        if !staged.changed {
            continue;
        }
        let pointer = world
            .get_component_mut::<ScriptReferenceTable>(entity_from_bits(entity_bits))
            .map(std::ptr::from_mut)
            .ok_or_else(|| {
                PacketFailure::new(
                    PacketStatus::NotFound,
                    "reference table vanished before commit",
                )
            })?;
        targets.insert(entity_bits, pointer);
    }

    let results = pending
        .into_iter()
        .map(|pending| {
            let graph_revision = tables
                .get(&pending.entity_bits)
                .ok_or_else(|| {
                    PacketFailure::new(PacketStatus::Internal, "staged table result is absent")
                })?
                .table
                .graph_revision();
            Ok(InstallHandleResult {
                winner_gc_handle: pending.winner_gc_handle,
                graph_revision,
                flags: pending.flags,
            })
        })
        .collect::<PacketResult<Vec<_>>>()?;
    let mut commits = Vec::new();
    for (entity_bits, staged) in tables {
        if !staged.changed {
            continue;
        }
        let target = targets.remove(&entity_bits).ok_or_else(|| {
            PacketFailure::new(PacketStatus::Internal, "reference table target is absent")
        })?;
        commits.push((target, staged.table));
    }
    if changed {
        world
            .resource_mut::<ScriptStorageEpoch>()
            .advance()
            .map_err(|error| PacketFailure::new(PacketStatus::Internal, error.to_string()))?;
    }
    for (target, staged) in commits {
        unsafe { target.replace(staged) };
    }

    let storage_epoch = world.resource::<ScriptStorageEpoch>().get();
    let mut response = ResponseEncoder::new::<InstallHandleResult>(
        view.header(),
        0,
        storage_epoch,
        results.len(),
    )?;
    for (index, result) in results.iter().enumerate() {
        response.set_top_record(index, result)?;
    }
    response.finish()
}

pub(super) fn live_handles(world: &World) -> PacketResult<HashSet<u64>> {
    let mut handles = HashSet::new();
    for (_, pointer) in
        world.iter_component_by_id(acacia_core::ComponentTypeId::of::<ScriptReferenceTable>())
    {
        let table = unsafe { &*pointer.cast::<ScriptReferenceTable>() };
        for (_, entry) in table.iter() {
            if entry.gc_handle().0 != 0 && !handles.insert(entry.gc_handle().0) {
                return Err(PacketFailure::new(
                    PacketStatus::Internal,
                    "two live reference objects alias one GC handle",
                ));
            }
        }
    }
    Ok(handles)
}

fn compare_owner(left: OwnerKey, right: OwnerKey) -> std::cmp::Ordering {
    (
        u32::from(left.owner_kind),
        left.entity_bits,
        left.concrete_type_id,
        left.layout_id,
        left.table_owner_id,
        left.reference_id,
    )
        .cmp(&(
            u32::from(right.owner_kind),
            right.entity_bits,
            right.concrete_type_id,
            right.layout_id,
            right.table_owner_id,
            right.reference_id,
        ))
}

struct FfiEntityBits(u64);

impl From<acacia_core::Entity> for FfiEntityBits {
    fn from(entity: acacia_core::Entity) -> Self {
        Self((u64::from(entity.generation()) << 32) | u64::from(entity.index()))
    }
}

fn revision_conflict(message: &'static str) -> PacketFailure {
    PacketFailure::new(PacketStatus::RevisionConflict, message)
}
