mod commit;
mod core;
mod dispatch;
mod method;
mod owner;
mod packet;
mod patch;
mod prepare;
mod protocol;

pub use commit::{AdoptionIdentity, CommitBody, CommitHandleRecord, CommitReceipt, RetirementIdentity};
pub use core::{
    DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES, DYNAMIC_FIELD_FLAG_IS_NULL, DYNAMIC_FIELD_KNOWN_FLAGS, DynamicEncoding,
    FETCH_FLAG_ALL_DYNAMIC_FIELDS, FETCH_FLAG_FIXED_BLOB, FETCH_FLAG_METADATA_ONLY, FETCH_FLAG_RESOLVE_REFERENCES,
    FETCH_KNOWN_FLAGS, INSTALL_HANDLE_RESULT_FLAG_EXISTING_WINNER, INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
    INSTALL_HANDLE_RESULT_KNOWN_FLAGS, Opcode, OwnerKind, PACKET_ABI_VERSION, PACKET_ALIGNMENT, PACKET_FLAG_FATAL,
    PACKET_FLAG_RESET_CACHES, PACKET_FLAG_RESPONSE, PACKET_FLAG_UNCHANGED, PACKET_HEADER_BYTES, PACKET_KNOWN_FLAGS,
    PACKET_MAGIC, PATCH_FLAG_DETACHED_REFERENCE_IDS, PATCH_KNOWN_FLAGS, PHASE_ENTRY_FLAG_INVOKE,
    PHASE_ENTRY_FLAG_START, PHASE_ENTRY_KNOWN_FLAGS, PREPARE_RECEIPT_FLAG_CREATED_TABLE,
    PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS, PREPARE_RECEIPT_FLAG_NO_TABLE, PREPARE_RECEIPT_KNOWN_FLAGS, PacketDirection,
    PacketStatus, RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT, RESOLVED_REFERENCE_FLAG_NAME_PRESENT,
    RESOLVED_REFERENCE_FLAG_NULL, RESOLVED_REFERENCE_KNOWN_FLAGS, ReferenceRole, ScriptDispatchControl,
    ScriptDispatchPhase, WireError, WireRecord, WireResult, read_u16, read_u32, read_u64, write_u16, write_u32,
    write_u64,
};
pub use dispatch::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchFixedBlob, DispatchLifecycleEntry, DispatchPhaseEntry,
    DispatchPhaseRecord,
};
pub use method::DispatchMethodEntry;
pub use owner::{DynamicFieldRecord, FetchQuery, OwnerKey, OwnerSnapshot, ResolvedReferenceRecord};
pub use packet::{PacketBuilder, PacketView};
pub use patch::{
    InstallHandleRecord, InstallHandleResult, NonReferencePatch, OwnerRevisionRecord, PatchOwnerRecord, PatchResult,
};
pub use prepare::{
    AdoptionField, AdoptionNode, MutationPatch, PrepareReceipt, PrepareSourceRecord, PreparedPlanHeader,
};
pub use protocol::{Digest128, PacketHeader, WireRange};

#[cfg(test)]
#[path = "../tests/script_packet/wire/record_tests/mod.rs"]
mod record_tests;
#[cfg(test)]
#[path = "../tests/script_packet/wire/test_support/mod.rs"]
mod test_support;
#[cfg(test)]
#[path = "../tests/script_packet/wire/validation_tests/mod.rs"]
mod validation_tests;
