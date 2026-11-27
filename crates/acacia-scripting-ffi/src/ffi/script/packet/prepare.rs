use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::World;
use acacia_script_fields::field_map::{
    FieldBlobEntry, FieldMapResource, element_fixed_size, validate_dynamic_field_payload,
};
use acacia_script_fields::reference_table::{
    DetachedReferenceNode, ReferenceId, ReferenceMutationPatch, ReferenceMutationSource,
    ReferenceOwnerId, ReferencePayload, ReferenceRoot,
};
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::limits::ensure_owner_payload_bytes;
use acacia_scripting_core::script_packet::transaction::PreparedReferenceTransaction;
use acacia_scripting_core::script_packet::wire::{
    AdoptionField, AdoptionNode, MutationPatch, OwnerKind, PATCH_FLAG_DETACHED_REFERENCE_IDS,
    PREPARE_RECEIPT_FLAG_CREATED_TABLE, PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS,
    PREPARE_RECEIPT_FLAG_NO_TABLE, PacketStatus, PacketView, PrepareReceipt, PrepareSourceRecord,
    WireRange, WireRecord,
};
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use {
    acacia_script_fields::field_map::FieldStorage,
    acacia_scripting_core::script_packet::revision::ScriptStorageEpoch,
};
use {
    acacia_script_fields::{
        DynamicFieldValue, DynamicScriptFields, PendingScriptFields, ScriptReferenceTable,
    },
    acacia_scripting_core::ManagedScriptStore,
};

use super::decode::{PacketFailure, PacketResult, ResponseEncoder, validate_top_level};
use super::fetch::{copy_fixed, script_payload};
use super::owner::{
    ScriptOwnerIdentity, ScriptPacketRevisionStore, entity_from_bits, validate_script_attachment,
};
use super::transaction::{
    PreparedEntry, PreparedScriptSource, PreparedSource, PreparedTransactionRegistry,
    TransactionLock, digest_to_wire, require_active_serial, staged_bytes,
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

include!("prepare/decode.rs");
include!("prepare/script.rs");
include!("prepare/reference.rs");
include!("prepare/mutation.rs");
