pub(crate) use std::cell::Cell;
pub(crate) use std::collections::BTreeMap;
pub(crate) use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub(crate) use acacia_core::Entity;
pub(crate) use acacia_ecs::World;
pub(crate) use acacia_script_fields::field_map::{
    DYNAMIC_TAG_I32, DYNAMIC_TAG_STRING, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
    DynamicReferenceRole, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata,
    FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
};
pub(crate) use acacia_scripting_core::dispatch::ScriptDispatcher;
pub(crate) use acacia_scripting_core::ffi::world_ptr::enter_world;
pub(crate) use acacia_scripting_core::managed_dispatch::{
    ActiveManagedDispatchSerial, DispatchCollisionBatchEntry, DispatchControlBatch,
    ManagedDispatchState, ManagedDispatchTransactionCleanup, dispatch_controls,
};
pub(crate) use acacia_scripting_core::script_packet::ScriptStorageEpoch;
pub(crate) use acacia_scripting_core::script_packet::transaction::PreparedTransactionState;
pub(crate) use acacia_scripting_core::script_packet::wire::{
    AdoptionIdentity, AdoptionNode, CommitBody, CommitHandleRecord, CommitReceipt,
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL, Digest128,
    DispatchContactPoint3D, DispatchControlRecord, DispatchTriggerEntry, DynamicFieldRecord,
    FETCH_FLAG_ALL_DYNAMIC_FIELDS, FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY,
    FETCH_FLAG_RESOLVE_REFERENCES, FetchQuery, INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER,
    INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE, InstallHandleRecord, InstallHandleResult,
    MutationPatch, NonReferencePatch, Opcode, OwnerKey, OwnerRevisionRecord, OwnerSnapshot,
    PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_FLAG_UNCHANGED, PACKET_HEADER_BYTES,
    PATCH_FLAG_DETACHED_REFERENCE_IDS, PacketHeader, PacketStatus, PacketView, PatchOwnerRecord,
    PatchResult, PrepareReceipt, PrepareSourceRecord, PreparedPlanHeader,
    RESOLVED_REFERENCE_FLAG_NULL, ReferenceRole, ResolvedReferenceRecord, RetirementIdentity,
    ScriptDispatchControl, WireRecord,
};
pub(crate) use acacia_scripting_core::script_type_map::ScriptTypeMap;
pub(crate) use {
    acacia_script_fields::reference_table::GCHandle,
    acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId},
};
pub(crate) use {
    acacia_script_fields::{
        DynamicFieldValue, PendingScriptFields, ReferenceId, ReferencePayload, ScriptReferenceTable,
    },
    acacia_scripting_core::{
        FfiEntity, FfiGCHandle, FfiScriptTypeId, ManagedScriptEntry, ManagedScriptStore,
        ScriptFieldMutation, ScriptMutationBatch, ScriptMutationJournal, ScriptSlot, StatusCode,
    },
};

pub(in crate::ffi::script::packet::tests) use crate::ffi::script::packet::install::live_handles;
pub(in crate::ffi::script::packet::tests) use crate::ffi::script::packet::owner::entity_from_bits;
pub(in crate::ffi::script::packet::tests) use crate::ffi::script::packet::transaction::PreparedTransactionRegistry;
pub(in crate::ffi::script::packet::tests) use crate::ffi::script::packet::{
    abort_expired_transactions, acacia_script_exchange,
};

pub(crate) const TYPE_A: u64 = 0x1001;
pub(crate) const TYPE_B: u64 = 0x1002;
pub(crate) const REFERENCE_TYPE: u64 = 0x2001;
pub(crate) const DISPATCH_SERIAL: u64 = 41;

thread_local! {
    pub(crate) static REVERSE_TRANSACTION_OWNER: Cell<Option<OwnerKey>> = const { Cell::new(None) };
    pub(crate) static RETIREMENT_DISPATCH_EPOCH: Cell<u64> = const { Cell::new(0) };
}

pub(crate) static REVERSE_TRANSACTION_OK: AtomicBool = AtomicBool::new(false);
pub(crate) static REVERSE_TRANSACTION_REQUEST: AtomicU64 = AtomicU64::new(10_000);
