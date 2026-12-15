#[cfg(feature = "managed")]
pub mod limits;
pub mod revision;
#[cfg(feature = "managed")]
pub mod transaction;
#[cfg(feature = "managed")]
pub mod wire;

#[cfg(feature = "managed")]
pub use limits::{
    FIXED_ARENA_MAX_PAGES, FIXED_ARENA_PAGE_BYTES, FIXED_ARENA_SLOT_HEADER_BYTES, FIXED_ARENA_WORD_BYTES, LimitError,
    LimitKind, MAX_ACTIVE_TRANSACTIONS_PER_TABLE_OR_SOURCE, MAX_ACTIVE_TRANSACTIONS_PER_WORLD, MAX_ADOPTED_NODES,
    MAX_COLLECTION_ELEMENTS, MAX_DYNAMIC_FIELD_BYTES, MAX_FETCH_QUERIES, MAX_FIXED_BLOB_BYTES, MAX_MUTATION_PATCHES,
    MAX_NODE_FIELDS, MAX_OWNER_PAYLOAD_BYTES, MAX_PACKET_BYTES, MAX_PHASE_ENTRIES, MAX_RESOLVED_REFERENCE_OCCURRENCES,
    MAX_STAGED_TRANSACTION_BYTES, MAX_STAGED_WORLD_BYTES, MAX_TEXT_BYTES, ensure_dynamic_field_bytes,
    ensure_fixed_blob_bytes, ensure_limit, ensure_owner_payload_bytes, ensure_packet_bytes, ensure_text_bytes,
};
pub use revision::{
    DynamicFieldRevision, FixedRevision, GraphRevision, OwnerRevision, Revision, RevisionCounter, RevisionExhausted,
    RevisionReservation, ScriptStorageEpoch, TransactionId, ZeroRevision,
};
#[cfg(feature = "managed")]
pub use transaction::digests::terminal_digest;
#[cfg(feature = "managed")]
pub use transaction::error::PreparedTransactionError;
#[cfg(feature = "managed")]
pub use transaction::{
    PlanDigest, PreparedAdoption, PreparedCommitHandle, PreparedReferenceTransaction, PreparedRetirement,
    PreparedTransactionState, RetirementReason,
};
#[cfg(feature = "managed")]
pub use wire::{
    AdoptionField, AdoptionIdentity, AdoptionNode, CommitBody, CommitHandleRecord, CommitReceipt,
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL, DYNAMIC_FIELD_KNOWN_FLAGS, Digest128,
    DispatchAttachmentEntry, DispatchControlRecord, DispatchFixedBlob, DispatchLifecycleEntry, DispatchMethodEntry,
    DispatchPhaseEntry, DispatchPhaseRecord, DynamicEncoding, DynamicFieldRecord, FETCH_FLAG_ALL_DYNAMIC_FIELDS,
    FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY, FETCH_FLAG_RESOLVE_REFERENCES, FETCH_KNOWN_FLAGS, FetchQuery,
    INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER, INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
    INSTALL_HANDLE_RESULT_KNOWN_FLAGS, InstallHandleRecord, InstallHandleResult, MutationPatch, NonReferencePatch,
    Opcode, OwnerKey, OwnerKind, OwnerRevisionRecord, OwnerSnapshot, PACKET_ABI_VERSION, PACKET_ALIGNMENT,
    PACKET_FLAG_FATAL, PACKET_FLAG_RESET_CACHES, PACKET_FLAG_RESPONSE, PACKET_FLAG_UNCHANGED, PACKET_HEADER_BYTES,
    PACKET_KNOWN_FLAGS, PACKET_MAGIC, PATCH_FLAG_DETACHED_REFERENCE_IDS, PATCH_KNOWN_FLAGS, PHASE_ENTRY_FLAG_INVOKE,
    PHASE_ENTRY_FLAG_START, PHASE_ENTRY_KNOWN_FLAGS, PREPARE_RECEIPT_FLAG_CREATED_TABLE,
    PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS, PREPARE_RECEIPT_FLAG_NO_TABLE, PREPARE_RECEIPT_KNOWN_FLAGS, PacketBuilder,
    PacketDirection, PacketHeader, PacketStatus, PacketView, PatchOwnerRecord, PatchResult, PrepareReceipt,
    PrepareSourceRecord, PreparedPlanHeader, RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT,
    RESOLVED_REFERENCE_FLAG_NAME_PRESENT, RESOLVED_REFERENCE_FLAG_NULL, RESOLVED_REFERENCE_KNOWN_FLAGS, ReferenceRole,
    ResolvedReferenceRecord, RetirementIdentity, ScriptDispatchControl, ScriptDispatchPhase, WireError, WireRange,
    WireRecord, WireResult, read_u16, read_u32, read_u64, write_u16, write_u32, write_u64,
};
